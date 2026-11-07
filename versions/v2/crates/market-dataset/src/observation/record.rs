use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity,
    SourceRoute, TypedObservation, VenueId,
};

use super::cursor::RecordCursor;
use super::metric_codec::{decode_metrics, encode_metrics, validate_metrics};
use super::open_interest::{
    OpenInterestRecordContext, context_is_valid as open_interest_context_is_valid,
    decode_context as decode_open_interest_context, encode_context as encode_open_interest_context,
    payload_requires_context as open_interest_payload_requires_context,
};
use super::payload_codec::{decode_payload, encode_payload};
use super::reference::{
    ReferenceRecordContext, decode_reference_context, encode_reference_context,
    payload_is_compatible, payload_requires_context,
};
use super::semantic_validation::{metric_values_are_valid, payload_values_are_valid};

mod builders;

const SEGMENT_MAGIC: &[u8; 8] = b"V2OBS001";

/// Strict typed companion row. Settings identity is carried by the source.
#[derive(Clone, Debug, PartialEq)]
pub struct ObservationRecord {
    pub observation: TypedObservation,
    pub metrics: Box<[v2_market_observation::MetricSnapshot]>,
    pub reference: Option<Box<ReferenceRecordContext>>,
    pub open_interest: Option<Box<OpenInterestRecordContext>>,
    pub liquidation: Option<Box<super::LiquidationRecordContext>>,
    pub global_account_change: Option<Box<super::GlobalAccountRecordContext>>,
}

impl From<TypedObservation> for ObservationRecord {
    fn from(observation: TypedObservation) -> Self {
        Self {
            observation,
            metrics: Box::new([]),
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account_change: None,
        }
    }
}

impl ObservationRecord {
    /// Local request order for F1, otherwise the unchanged provider sequence.
    pub(crate) fn ordering_ordinal(&self) -> u64 {
        match self.observation.payload {
            ObservationPayload::GlobalAccountRatioDetails(value) => value.request_sequence,
            ObservationPayload::GlobalAccountQuality(value) => value.assessment_sequence,
            _ => self.observation.header.sample.provider_sequence,
        }
    }

    /// Namespaced deterministic tie key; existing scalar helper stays compatible.
    pub(crate) fn ordering_key(&self) -> (u8, u64) {
        (
            u8::from(matches!(
                &self.observation.payload,
                ObservationPayload::GlobalAccountQuality(_)
            )),
            self.ordering_ordinal(),
        )
    }

    #[must_use]
    pub(crate) fn causal_order(&self) -> (u64, u64, u16, u8, u64, u64) {
        let header = self.observation.header;
        (
            header.sample.receive_time_us,
            header.sample.event_time_us,
            header.family.code(),
            1,
            header.sample.source.source_generation,
            self.ordering_ordinal(),
        )
    }
    /// Mixed-type replay uses a namespace; legacy family-specific callers do not.
    pub(crate) fn namespaced_causal_order(&self) -> (u64, u64, u16, u8, u64, (u8, u64)) {
        let (r, e, f, kind, generation, _) = self.causal_order();
        (r, e, f, kind, generation, self.ordering_key())
    }
}

pub(crate) fn encode_segment(rows: &[ObservationRecord]) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(SEGMENT_MAGIC.len() + rows.len() * 160);
    output.extend_from_slice(SEGMENT_MAGIC);
    for row in rows {
        let body = encode_record(row)?;
        let length = u32::try_from(body.len()).map_err(|_| "observation row too large")?;
        output.extend_from_slice(&length.to_le_bytes());
        output.extend_from_slice(&body);
    }
    Ok(output)
}

pub(crate) fn decode_segment(bytes: &[u8]) -> Result<Vec<ObservationRecord>, String> {
    if !bytes.starts_with(SEGMENT_MAGIC) {
        return Err("unsupported observation segment schema".to_owned());
    }
    let mut cursor = RecordCursor::new(&bytes[SEGMENT_MAGIC.len()..]);
    let mut rows = Vec::new();
    while cursor.remaining() > 0 {
        let length = cursor.u32()? as usize;
        rows.push(decode_record(cursor.take(length)?)?);
    }
    Ok(rows)
}

fn encode_record(row: &ObservationRecord) -> Result<Vec<u8>, String> {
    if !record_is_semantically_valid(row) {
        return Err("invalid observation record payload".to_owned());
    }
    let observation = row.observation;
    let header = observation.header;
    let source = header.sample.source;
    let mut body = Vec::with_capacity(160);
    push_u32(&mut body, header.schema_version);
    push_u16(&mut body, header.data_class.code());
    push_u16(&mut body, header.family.code());
    push_u16(&mut body, source.venue.code());
    push_u16(&mut body, source.market_family.code());
    push_u16(&mut body, source.route.code());
    push_u16(&mut body, source.provenance.code());
    let pair = source.pair.as_str().as_bytes();
    body.push(u8::try_from(pair.len()).map_err(|_| "pair identity too long")?);
    body.extend_from_slice(pair);
    for value in [
        source.source_generation,
        source.settings_revision,
        source.settings_fingerprint,
        header.sample.provider_sequence,
        header.sample.event_time_us,
        header.sample.receive_time_us,
    ] {
        push_u64(&mut body, value);
    }
    body.push(u8::try_from(header.limitations.len()).map_err(|_| "too many limitations")?);
    for limitation in header.limitations.iter() {
        push_u16(&mut body, limitation.code());
    }
    encode_payload(&mut body, observation.payload);
    encode_metrics(
        &mut body,
        &row.metrics,
        row.reference.is_some() || row.open_interest.is_some() || row.liquidation.is_some(),
    )?;
    encode_reference_context(&mut body, row.reference.as_deref().copied())?;
    encode_open_interest_context(&mut body, row.open_interest.as_deref().copied())?;
    super::liquidation::codec::encode_context(&mut body, row.liquidation.as_deref().copied())?;
    super::positioning::encode_context(&mut body, row.global_account_change.as_deref().copied())?;
    if body.len() > super::MAX_OBSERVATION_RECORD_BYTES {
        return Err("observation row exceeds 16 KiB".to_owned());
    }
    Ok(body)
}

pub(crate) fn encoded_record_len(row: &ObservationRecord) -> Result<usize, String> {
    encode_record(row).map(|body| body.len() + std::mem::size_of::<u32>())
}

fn decode_record(bytes: &[u8]) -> Result<ObservationRecord, String> {
    let mut cursor = RecordCursor::new(bytes);
    let schema_version = cursor.u32()?;
    if schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION {
        return Err("unsupported observation record schema".to_owned());
    }
    let data_class = DataClass::from_code(cursor.u16()?).map_err(code_error)?;
    let family = ObservationFamily::from_code(cursor.u16()?).map_err(code_error)?;
    let venue = VenueId::from_code(cursor.u16()?).map_err(code_error)?;
    let market_family = MarketFamily::from_code(cursor.u16()?).map_err(code_error)?;
    let route = SourceRoute::from_code(cursor.u16()?).map_err(code_error)?;
    let provenance = IdentityProvenance::from_code(cursor.u16()?).map_err(code_error)?;
    let pair = PairIdentity::new(cursor.text()?).map_err(code_error)?;
    let source = SourceIdentity::new(
        venue,
        market_family,
        pair,
        route,
        provenance,
        cursor.u64()?,
        cursor.u64()?,
        cursor.u64()?,
    );
    let sample = ProviderSampleIdentity::new(source, cursor.u64()?, cursor.u64()?, cursor.u64()?)
        .map_err(code_error)?;
    let limitation_count = usize::from(cursor.u8()?);
    let mut limitations = Vec::with_capacity(limitation_count);
    for _ in 0..limitation_count {
        limitations.push(LimitationCode::from_code(cursor.u16()?).map_err(code_error)?);
    }
    let limitation_set =
        v2_market_observation::LimitationSet::from_codes(limitations.iter().copied());
    let payload = decode_payload(&mut cursor, family, sample, limitation_set)?;
    let metrics = decode_metrics(&mut cursor, payload)?;
    let global_account_change = super::positioning::decode_context(payload, &mut cursor)?;
    let (reference, open_interest, liquidation) = if super::liquidation::is_payload(payload) {
        (
            None,
            None,
            super::liquidation::codec::decode_context(&mut cursor)?,
        )
    } else if open_interest_payload_requires_context(payload) {
        (None, decode_open_interest_context(&mut cursor)?, None)
    } else {
        (decode_reference_context(&mut cursor)?, None, None)
    };
    if cursor.remaining() != 0 {
        return Err("invalid observation record payload".to_owned());
    }
    let mut record = ObservationRecord::with_metrics(
        Observation::new(
            ObservationHeader::new(data_class, family, sample, limitations),
            payload,
        ),
        metrics,
    );
    record.reference = reference.map(Box::new);
    record.open_interest = open_interest.map(Box::new);
    record.liquidation = liquidation.map(Box::new);
    record.global_account_change = global_account_change.map(Box::new);
    if !record_is_semantically_valid(&record) {
        return Err("invalid observation record payload".to_owned());
    }
    Ok(record)
}

pub(in crate::observation) fn record_is_semantically_valid(row: &ObservationRecord) -> bool {
    let observation = row.observation;
    let payload = observation.payload;
    let sample = observation.header.sample;
    payload.family() == observation.header.family
        && payload.data_class() == observation.header.data_class
        && payload_values_are_valid(payload)
        && super::liquidation::record_is_valid(row)
        && super::positioning::record_is_valid(row)
        && quality_header_matches(observation)
        && validate_metrics(payload, sample, &row.metrics)
        && metric_values_are_valid(&row.metrics)
        && (row.reference.is_none() || payload_is_compatible(payload))
        && (!payload_requires_context(payload) || row.reference.is_some())
        && open_interest_context_is_valid(
            payload,
            sample,
            &row.metrics,
            row.open_interest.as_deref().copied(),
        )
}

fn quality_header_matches(observation: TypedObservation) -> bool {
    match observation.payload {
        ObservationPayload::GlobalAccountQuality(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::GlobalAccountRatioDetails(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::ForcedLiquidationDetails(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::ReferenceSourceQuality(value) => {
            value.is_semantically_valid()
                && value.family == observation.header.family
                && value.identity == observation.header.sample
                && value.limitations == observation.header.limitations
        }
        ObservationPayload::OpenInterestSourceQuality(value) => {
            value.is_semantically_valid()
                && value.family == observation.header.family
                && value.identity == observation.header.sample
                && value.limitations == observation.header.limitations
        }
        _ => true,
    }
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid observation identity: {error:?}")
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend(value.to_le_bytes());
}
fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend(value.to_le_bytes());
}
fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}
