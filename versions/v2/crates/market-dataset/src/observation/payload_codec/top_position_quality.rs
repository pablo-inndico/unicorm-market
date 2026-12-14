//! Append-only operational quality; absent clock encodings are canonical.
use super::super::cursor::RecordCursor;
use v2_market_observation::{
    SampledSourceReason,
    positioning::top_position::quality::{
        TopTraderPositionQuality, TopTraderPositionQualityKind, TopTraderPositionSamplerTelemetry,
    },
};

pub(super) fn encode(output: &mut Vec<u8>, value: TopTraderPositionQuality) {
    output.extend([19, 1, value.kind.code()]);
    for n in [value.assessment_sequence, value.assessed_at_us] {
        super::push_u64(output, n);
    }
    for v in [
        value.request_sequence,
        value.request_started_us,
        value.received_at_us,
        value.period_end_us,
    ] {
        super::push_option_u64(output, v);
    }
    super::push_u64(output, value.unknown_lineage_overflows);
    output.push(value.sampler_reason.map_or(0, SampledSourceReason::code));
    output.push(u8::from(value.telemetry.is_some()));
    if let Some(t) = value.telemetry {
        for n in [t.last_request_sequence, t.requests, t.rate_limits] {
            super::push_u64(output, n);
        }
        for n in [t.queue_capacity, t.queue_depth, t.queue_high_water] {
            super::push_u64(
                output,
                u64::try_from(n).expect("supported targets encode usize counts as u64"),
            );
        }
        for n in [t.dropped_outputs, t.backoff_us] {
            super::push_u64(output, n);
        }
    }
}
fn option(cursor: &mut RecordCursor<'_>) -> Result<Option<u64>, String> {
    let present = cursor.boolean()?;
    let value = cursor.u64()?;
    if present {
        Ok(Some(value))
    } else if value == 0 {
        Ok(None)
    } else {
        Err("noncanonical absent quality field".to_owned())
    }
}
fn count(cursor: &mut RecordCursor<'_>) -> Result<usize, String> {
    usize::try_from(cursor.u64()?).map_err(|_| "quality count overflows usize".to_owned())
}
pub(super) fn decode(cursor: &mut RecordCursor<'_>) -> Result<TopTraderPositionQuality, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported top-position quality schema".to_owned());
    }
    let kind = TopTraderPositionQualityKind::from_code(cursor.u8()?)
        .map_err(|_| "unknown top-position quality kind".to_owned())?;
    let assessment_sequence = cursor.u64()?;
    let assessed_at_us = cursor.u64()?;
    let request_sequence = option(cursor)?;
    let request_started_us = option(cursor)?;
    let received_at_us = option(cursor)?;
    let period_end_us = option(cursor)?;
    let unknown_lineage_overflows = cursor.u64()?;
    let sampler_reason = match cursor.u8()? {
        0 => None,
        code => Some(
            SampledSourceReason::from_code(code)
                .map_err(|_| "unknown quality sampler reason".to_owned())?,
        ),
    };
    let telemetry = if cursor.boolean()? {
        Some(TopTraderPositionSamplerTelemetry {
            last_request_sequence: cursor.u64()?,
            requests: cursor.u64()?,
            rate_limits: cursor.u64()?,
            queue_capacity: count(cursor)?,
            queue_depth: count(cursor)?,
            queue_high_water: count(cursor)?,
            dropped_outputs: cursor.u64()?,
            backoff_us: cursor.u64()?,
        })
    } else {
        None
    };
    let value = TopTraderPositionQuality {
        assessment_sequence,
        assessed_at_us,
        kind,
        request_sequence,
        request_started_us,
        received_at_us,
        period_end_us,
        unknown_lineage_overflows,
        sampler_reason,
        telemetry,
    };
    if !value.is_valid() {
        return Err("invalid top-position quality fields".to_owned());
    }
    Ok(value)
}
#[cfg(test)]
#[path = "top_position_quality_spec.rs"]
mod spec;
