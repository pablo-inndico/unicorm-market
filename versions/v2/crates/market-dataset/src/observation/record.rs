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
mod wire;
use super::{MAX_OBSERVATION_RECORD_BYTES, liquidation, positioning, top_account, top_position};
mod quality_header;
use quality_header::quality_header_matches;

const SEGMENT_MAGIC: &[u8; 8] = b"V2OBS001";

/// Strict typed companion row. Settings identity is carried by the source.
#[derive(Clone, Debug, PartialEq)]
pub struct ObservationRecord {
    pub observation: TypedObservation,
    pub input_context: Option<Box<super::RecordedInputContext>>,
    pub metrics: Box<[v2_market_observation::MetricSnapshot]>,
    pub reference: Option<Box<ReferenceRecordContext>>,
    pub open_interest: Option<Box<OpenInterestRecordContext>>,
    pub liquidation: Option<Box<super::LiquidationRecordContext>>,
    pub global_account_change: Option<Box<super::GlobalAccountRecordContext>>,
    pub top_position_change: Option<Box<super::TopTraderPositionRecordContext>>,
    pub top_account_change: Option<Box<super::TopTraderAccountRecordContext>>,
}

impl From<TypedObservation> for ObservationRecord {
    fn from(observation: TypedObservation) -> Self {
        Self {
            observation,
            input_context: None,
            metrics: Box::new([]),
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account_change: None,
            top_account_change: None,
            top_position_change: None,
        }
    }
}

impl ObservationRecord {
    /// Local request order for F1, otherwise the unchanged provider sequence.
    pub(crate) fn ordering_ordinal(&self) -> u64 {
        match self.observation.payload {
            ObservationPayload::TopTraderPositionRatioDetails(v) => v.request_sequence,
            ObservationPayload::TopTraderPositionQuality(v) => v.assessment_sequence,
            ObservationPayload::TopTraderAccountRatioDetails(v) => v.request_sequence,
            ObservationPayload::TopTraderAccountQuality(v) => v.assessment_sequence,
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
                    | ObservationPayload::TopTraderAccountQuality(_)
                    | ObservationPayload::TopTraderPositionQuality(_)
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
    let bytes = wire::encode_record(row)?;
    let bytes = if let Some(input) = row.input_context.as_deref() {
        super::input_context::envelope::wrap(bytes, input)?
    } else {
        bytes
    };
    if bytes.len() > super::MAX_OBSERVATION_RECORD_BYTES {
        return Err("observation row exceeds 16 KiB including input context".to_owned());
    }
    Ok(bytes)
}

pub(crate) fn encoded_record_len(row: &ObservationRecord) -> Result<usize, String> {
    encode_record(row).map(|body| body.len() + std::mem::size_of::<u32>())
}

fn decode_record(bytes: &[u8]) -> Result<ObservationRecord, String> {
    let (legacy, input) = super::input_context::envelope::split(bytes)?;
    let mut row = wire::decode_record(legacy)?;
    row.input_context = input.map(Box::new);
    super::input_context::validate(&row)?;
    Ok(row)
}

pub(in crate::observation) fn record_is_semantically_valid(row: &ObservationRecord) -> bool {
    let observation = row.observation;
    let payload = observation.payload;
    let sample = observation.header.sample;
    super::input_context::validate(row).is_ok()
        && payload.family() == observation.header.family
        && payload.data_class() == observation.header.data_class
        && payload_values_are_valid(payload)
        && super::liquidation::record_is_valid(row)
        && super::positioning::record_is_valid(row)
        && super::top_account::record_is_valid(row)
        && super::top_position::record_is_valid(row)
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
