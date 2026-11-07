use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, ProviderSampleIdentity, ReferenceAdmission,
    SourceIdentity, SourceRoute, VenueId,
};

use super::ReferenceInputRecord;
use crate::observation::cursor::RecordCursor;

pub(super) fn encode_optional_input(
    output: &mut Vec<u8>,
    value: Option<ReferenceInputRecord>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_identity(output, value.identity)?;
        encode_admission(output, value.admission);
    }
    Ok(())
}

pub(super) fn decode_optional_input(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ReferenceInputRecord>, String> {
    if !cursor.boolean()? {
        return Ok(None);
    }
    Ok(Some(ReferenceInputRecord {
        identity: decode_identity(cursor)?,
        admission: decode_admission(cursor)?,
    }))
}

pub(super) fn encode_optional_identity(
    output: &mut Vec<u8>,
    value: Option<ProviderSampleIdentity>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_identity(output, value)?;
    }
    Ok(())
}

pub(super) fn decode_optional_identity(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ProviderSampleIdentity>, String> {
    cursor
        .boolean()?
        .then(|| decode_identity(cursor))
        .transpose()
}

fn encode_identity(output: &mut Vec<u8>, value: ProviderSampleIdentity) -> Result<(), String> {
    let source = value.source;
    for code in [
        source.venue.code(),
        source.market_family.code(),
        source.route.code(),
        source.provenance.code(),
    ] {
        push_u16(output, code);
    }
    push_text(output, source.pair.as_str())?;
    for number in [
        source.source_generation,
        source.settings_revision,
        source.settings_fingerprint,
        value.provider_sequence,
        value.event_time_us,
        value.receive_time_us,
    ] {
        push_u64(output, number);
    }
    Ok(())
}

fn decode_identity(cursor: &mut RecordCursor<'_>) -> Result<ProviderSampleIdentity, String> {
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
    ProviderSampleIdentity::new(source, cursor.u64()?, cursor.u64()?, cursor.u64()?)
        .map_err(code_error)
}

pub(super) fn encode_admission(output: &mut Vec<u8>, value: ReferenceAdmission) {
    push_u64(output, value.admission_time_us);
    push_u64(output, value.admission_ordinal);
}

pub(super) fn decode_admission(
    cursor: &mut RecordCursor<'_>,
) -> Result<ReferenceAdmission, String> {
    ReferenceAdmission::new(cursor.u64()?, cursor.u64()?).map_err(code_error)
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid reference identity: {error:?}")
}

fn push_text(output: &mut Vec<u8>, value: &str) -> Result<(), String> {
    output.push(u8::try_from(value.len()).map_err(|_| "reference text too long")?);
    output.extend(value.as_bytes());
    Ok(())
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend(value.to_le_bytes());
}

fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}
