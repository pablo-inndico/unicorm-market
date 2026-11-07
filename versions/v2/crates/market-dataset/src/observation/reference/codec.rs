use v2_market_observation::{
    FormulaId, LimitationCode, LimitationSet, MetricId, MetricIdentity, MetricSnapshot,
    ObservationAvailability, PriceDivergenceAssessment, ProviderBasisReconciliationAssessment,
};
use v2_runtime_core::MeasurementUnit;

use super::identity_codec::{
    decode_admission, decode_optional_identity, decode_optional_input, encode_admission,
    encode_optional_identity, encode_optional_input,
};
use super::{ReferenceBoundaryRecord, ReferenceRecordContext};
use crate::observation::cursor::RecordCursor;

const TRAILER_TAG: [u8; 2] = *b"R1";
const TRAILER_SCHEMA: u16 = 1;

pub(crate) fn encode_reference_context(
    output: &mut Vec<u8>,
    context: Option<ReferenceRecordContext>,
) -> Result<(), String> {
    let Some(context) = context else {
        return Ok(());
    };
    if context.stale_after_us == 0 || context.admission.admission_ordinal == 0 {
        return Err("invalid reference context policy or admission".to_owned());
    }
    let mut body = Vec::with_capacity(512);
    push_u16(&mut body, TRAILER_SCHEMA);
    encode_admission(&mut body, context.admission);
    push_u64(&mut body, context.stale_after_us);
    push_u64(&mut body, context.max_cross_source_skew_us);
    encode_optional_assessment(&mut body, context.spot_perpetual_basis)?;
    encode_optional_assessment(&mut body, context.mark_index_premium)?;
    encode_optional_boundary(&mut body, context.boundary)?;
    encode_optional_reconciliation(&mut body, context.provider_reconciliation)?;
    output.extend(TRAILER_TAG);
    push_u32(
        output,
        u32::try_from(body.len()).map_err(|_| "reference context too large")?,
    );
    output.extend(body);
    Ok(())
}

pub(crate) fn decode_reference_context(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ReferenceRecordContext>, String> {
    if cursor.remaining() == 0 {
        return Ok(None);
    }
    if cursor.take(2)? != TRAILER_TAG {
        return Err("unknown observation reference trailer".to_owned());
    }
    let length = cursor.u32()? as usize;
    let mut body = RecordCursor::new(cursor.take(length)?);
    if body.u16()? != TRAILER_SCHEMA {
        return Err("unsupported observation reference trailer schema".to_owned());
    }
    let context = ReferenceRecordContext {
        admission: decode_admission(&mut body)?,
        stale_after_us: body.u64()?,
        max_cross_source_skew_us: body.u64()?,
        spot_perpetual_basis: decode_optional_assessment(&mut body)?,
        mark_index_premium: decode_optional_assessment(&mut body)?,
        boundary: decode_optional_boundary(&mut body)?,
        provider_reconciliation: decode_optional_reconciliation(&mut body)?,
    };
    if body.remaining() != 0
        || context.stale_after_us == 0
        || context.admission.admission_ordinal == 0
    {
        return Err("invalid observation reference trailer".to_owned());
    }
    Ok(Some(context))
}

fn encode_optional_assessment(
    output: &mut Vec<u8>,
    value: Option<PriceDivergenceAssessment>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_metric(output, value.metric)?;
        encode_optional_identity(output, value.reference_input)?;
        encode_optional_identity(output, value.comparison_input)?;
    }
    Ok(())
}

fn decode_optional_assessment(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<PriceDivergenceAssessment>, String> {
    if !cursor.boolean()? {
        return Ok(None);
    }
    Ok(Some(PriceDivergenceAssessment {
        metric: decode_metric(cursor)?,
        reference_input: decode_optional_identity(cursor)?,
        comparison_input: decode_optional_identity(cursor)?,
    }))
}

fn encode_optional_boundary(
    output: &mut Vec<u8>,
    value: Option<ReferenceBoundaryRecord>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        push_u64(output, value.period_end_us);
        encode_optional_input(output, value.spot)?;
        encode_optional_input(output, value.perpetual)?;
        encode_optional_assessment(output, Some(value.basis))?;
    }
    Ok(())
}

fn decode_optional_boundary(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ReferenceBoundaryRecord>, String> {
    if !cursor.boolean()? {
        return Ok(None);
    }
    Ok(Some(ReferenceBoundaryRecord {
        period_end_us: cursor.u64()?,
        spot: decode_optional_input(cursor)?,
        perpetual: decode_optional_input(cursor)?,
        basis: decode_optional_assessment(cursor)?
            .ok_or_else(|| "missing reference boundary assessment".to_owned())?,
    }))
}

fn encode_optional_reconciliation(
    output: &mut Vec<u8>,
    value: Option<ProviderBasisReconciliationAssessment>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_metric(output, value.metric)?;
        for identity in [
            value.provider_input,
            value.spot_input,
            value.perpetual_input,
        ] {
            encode_optional_identity(output, identity)?;
        }
    }
    Ok(())
}

fn decode_optional_reconciliation(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ProviderBasisReconciliationAssessment>, String> {
    if !cursor.boolean()? {
        return Ok(None);
    }
    Ok(Some(ProviderBasisReconciliationAssessment {
        metric: decode_metric(cursor)?,
        provider_input: decode_optional_identity(cursor)?,
        spot_input: decode_optional_identity(cursor)?,
        perpetual_input: decode_optional_identity(cursor)?,
    }))
}

fn encode_metric(output: &mut Vec<u8>, metric: MetricSnapshot) -> Result<(), String> {
    push_u16(output, metric.identity.metric.code());
    push_u16(output, metric.identity.formula.code());
    push_text(output, metric.identity.unit.code())?;
    push_u64(output, metric.identity.window_us);
    output.push(u8::from(metric.value.is_some()));
    push_f64(output, metric.value.unwrap_or_default());
    push_u64(output, metric.observed_at_us);
    output.push(metric.availability.code());
    output.push(u8::try_from(metric.limitations.len()).map_err(|_| "too many limitations")?);
    for limitation in metric.limitations.iter() {
        push_u16(output, limitation.code());
    }
    Ok(())
}

fn decode_metric(cursor: &mut RecordCursor<'_>) -> Result<MetricSnapshot, String> {
    let identity = MetricIdentity::new(
        MetricId::from_code(cursor.u16()?).map_err(code_error)?,
        FormulaId::from_code(cursor.u16()?).map_err(code_error)?,
        MeasurementUnit::from_code(cursor.text()?)
            .map_err(|error| format!("invalid reference metric unit: {error:?}"))?,
        cursor.u64()?,
    )
    .map_err(code_error)?;
    let present = cursor.boolean()?;
    let value = cursor.f64()?;
    let observed_at_us = cursor.u64()?;
    let availability = ObservationAvailability::from_code(cursor.u8()?).map_err(code_error)?;
    let mut limitations = Vec::with_capacity(usize::from(cursor.u8()?));
    for _ in 0..limitations.capacity() {
        limitations.push(LimitationCode::from_code(cursor.u16()?).map_err(code_error)?);
    }
    Ok(MetricSnapshot {
        identity,
        value: present.then_some(value),
        observed_at_us,
        availability,
        limitations: LimitationSet::from_codes(limitations),
    })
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
fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend(value.to_le_bytes());
}
fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}
fn push_f64(output: &mut Vec<u8>, value: f64) {
    output.extend(value.to_bits().to_le_bytes());
}
