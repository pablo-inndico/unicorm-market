//! Optional F3 processing provenance, separate from provider facts and Settings.
/// Version1 P1 context, measured at the actual domain application boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionRecordContext {
    /// Positive per-generation input ordinal, never a native provider sequence.
    pub application_ordinal: u64,
    /// Canonical Unix microseconds; equals the attached metric assessment time.
    pub admitted_at_us: u64,
}
use super::{ObservationRecord, cursor::RecordCursor};
use v2_market_observation::{MetricSnapshot, ObservationPayload, ProviderSampleIdentity};
pub(super) fn is_payload(payload: ObservationPayload) -> bool {
    matches!(
        payload,
        ObservationPayload::TopTraderPositionRatioDetails(_)
            | ObservationPayload::TopTraderPositionQuality(_)
    )
}
pub(super) fn metrics_are_valid(
    sample: ProviderSampleIdentity,
    metrics: &[MetricSnapshot],
) -> bool {
    use v2_market_observation::{
        FormulaId, MetricId, ObservationAvailability as A,
        positioning::top_position::TOP_TRADER_POSITION_PERIOD_US as P,
    };
    use v2_runtime_core::MeasurementUnit;
    let [metric] = metrics else {
        return metrics.is_empty();
    };
    metric.identity.metric == MetricId::TopTraderPositionRatioChange
        && metric.identity.formula == FormulaId::RatioChangeV1
        && metric.identity.unit == MeasurementUnit::Ratio
        && metric.identity.window_us == P
        && metric.observed_at_us >= sample.receive_time_us
        && metric.value.is_none_or(|v| v.is_finite() && v >= -1.0)
        && (metric.availability == A::Authoritative) == metric.value.is_some()
        && (metric.availability != A::Authoritative || metric.limitations.is_empty())
}
pub(super) fn record_is_valid(row: &ObservationRecord) -> bool {
    if !is_payload(row.observation.payload) {
        return row.top_position_change.is_none();
    }
    if row.reference.is_some()
        || row.open_interest.is_some()
        || row.liquidation.is_some()
        || row.global_account_change.is_some()
        || row.top_account_change.is_some()
    {
        return false;
    }
    match row.top_position_change.as_deref() {
        None => row.metrics.is_empty(),
        Some(context) => {
            row.metrics.len() == 1
                && context.application_ordinal > 0
                && context.admitted_at_us > 0
                && context.admitted_at_us == row.metrics[0].observed_at_us
                && row.reference.is_none()
                && row.open_interest.is_none()
                && row.liquidation.is_none()
                && row.global_account_change.is_none()
                && row.top_account_change.is_none()
        }
    }
}
pub(super) fn encode_context(
    output: &mut Vec<u8>,
    context: Option<TopTraderPositionRecordContext>,
) -> Result<(), String> {
    if let Some(context) = context {
        if context.application_ordinal == 0 || context.admitted_at_us == 0 {
            return Err("invalid P1 context".into());
        }
        output.extend_from_slice(b"P1");
        output.extend_from_slice(&context.application_ordinal.to_le_bytes());
        output.extend_from_slice(&context.admitted_at_us.to_le_bytes());
    }
    Ok(())
}
pub(super) fn decode_context(
    payload: ObservationPayload,
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<TopTraderPositionRecordContext>, String> {
    if !is_payload(payload) || cursor.remaining() == 0 {
        return Ok(None);
    }
    if cursor.take(2)? != b"P1" {
        return Err("unsupported top-position context".into());
    }
    let context = TopTraderPositionRecordContext {
        application_ordinal: cursor.u64()?,
        admitted_at_us: cursor.u64()?,
    };
    if context.application_ordinal == 0 || context.admitted_at_us == 0 {
        return Err("invalid P1 context".into());
    }
    Ok(Some(context))
}
#[cfg(test)]
#[path = "top_position_spec.rs"]
mod spec;
