//! Mechanically retained legacy bodies; optional evidence lives outside these bytes.
use super::*;

pub(super) fn encode_record(row: &ObservationRecord) -> Result<Vec<u8>, String> {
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
    super::top_account::encode_context(&mut body, row.top_account_change.as_deref().copied())?;
    super::top_position::encode_context(&mut body, row.top_position_change.as_deref().copied())?;
    if body.len() > super::MAX_OBSERVATION_RECORD_BYTES {
        return Err("observation row exceeds 16 KiB".to_owned());
    }
    Ok(body)
}

pub(super) fn decode_record(bytes: &[u8]) -> Result<ObservationRecord, String> {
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
    let top_account_change = super::top_account::decode_context(payload, &mut cursor)?;
    let top_position_change = super::top_position::decode_context(payload, &mut cursor)?;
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
    record.top_account_change = top_account_change.map(Box::new);
    record.top_position_change = top_position_change.map(Box::new);
    if !record_is_semantically_valid(&record) {
        return Err("invalid observation record payload".to_owned());
    }
    Ok(record)
}
