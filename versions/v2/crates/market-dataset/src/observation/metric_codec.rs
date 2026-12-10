use v2_market_observation::{
    FormulaId, LimitationCode, LimitationSet, MetricId, MetricIdentity, MetricSnapshot,
    ObservationAvailability, ObservationPayload, ProviderSampleIdentity,
};
use v2_runtime_core::MeasurementUnit;

use super::cursor::RecordCursor;

const METRIC_SUFFIX: [u8; 2] = *b"M1";
#[cfg(test)]
mod rpi_version_spec;

pub(super) fn encode_metrics(
    output: &mut Vec<u8>,
    metrics: &[MetricSnapshot],
    force_empty_prefix: bool,
) -> Result<(), String> {
    if metrics.is_empty() && !force_empty_prefix {
        return Ok(());
    }
    output.extend(METRIC_SUFFIX);
    output.push(u8::try_from(metrics.len()).map_err(|_| "too many observation metrics")?);
    for metric in metrics {
        push_u16(output, metric.identity.metric.code());
        push_u16(output, metric.identity.formula.code());
        push_text(output, metric.identity.unit.code())?;
        push_u64(output, metric.identity.window_us);
        output.push(u8::from(metric.value.is_some()));
        push_f64(output, metric.value.unwrap_or_default());
        push_u64(output, metric.observed_at_us);
        output.push(metric.availability.code());
        output.push(
            u8::try_from(metric.limitations.len()).map_err(|_| "too many metric limitations")?,
        );
        for limitation in metric.limitations.iter() {
            push_u16(output, limitation.code());
        }
    }
    Ok(())
}

pub(super) fn validate_metrics(
    payload: ObservationPayload,
    sample: ProviderSampleIdentity,
    metrics: &[MetricSnapshot],
) -> bool {
    if metrics.is_empty() {
        return true;
    }
    if super::top_position::is_payload(payload) {
        return super::top_position::metrics_are_valid(sample, metrics);
    }
    if super::top_account::is_payload(payload) {
        return super::top_account::metrics_are_valid(sample, metrics);
    }
    if super::positioning::is_payload(payload) {
        return super::positioning::metrics_are_valid(sample, metrics);
    }
    if matches!(payload, ObservationPayload::CurrentOpenInterest { .. }) {
        return validate_open_interest_metrics(sample, metrics);
    }
    if !matches!(payload, ObservationPayload::ExecutedTradeRpi { .. }) || metrics.len() != 2 {
        return false;
    }
    let quantity = &metrics[0];
    let share = &metrics[1];
    matches!(
        (quantity.identity.formula, share.identity.formula),
        (
            FormulaId::RpiExecutedQuantityV1,
            FormulaId::RpiExecutedShareV1
        ) | (
            FormulaId::RpiExecutedQuantityV2,
            FormulaId::RpiExecutedShareV2
        )
    ) && quantity.identity.metric == MetricId::RpiExecutedQuantity
        && quantity.identity.unit == MeasurementUnit::BaseQuantity
        && share.identity.metric == MetricId::RpiExecutedShare
        && share.identity.unit == MeasurementUnit::Fraction
        && quantity.identity.window_us == share.identity.window_us
        && quantity.observed_at_us == sample.receive_time_us
        && share.observed_at_us == sample.receive_time_us
        && metric_state_is_coherent(quantity)
        && metric_state_is_coherent(share)
}

fn validate_open_interest_metrics(
    sample: ProviderSampleIdentity,
    metrics: &[MetricSnapshot],
) -> bool {
    if metrics.len() > 2 {
        return false;
    }
    let mut relative_seen = false;
    let mut marked_seen = false;
    metrics.iter().all(|metric| {
        let valid_identity = match metric.identity.metric {
            MetricId::OpenInterestChange => {
                relative_seen = !relative_seen;
                relative_seen
                    && metric.identity.formula == FormulaId::OpenInterestChangeV1
                    && metric.identity.unit == MeasurementUnit::Ratio
                    && metric
                        .value
                        .is_none_or(|value| value.is_finite() && value >= -1.0)
            }
            MetricId::OpenInterestMarkedQuoteAmount => {
                marked_seen = !marked_seen;
                marked_seen
                    && metric.identity.formula == FormulaId::OpenInterestMarkedQuoteAmountV1
                    && metric.identity.unit == MeasurementUnit::QuoteAmount
                    && metric
                        .value
                        .is_none_or(|value| value.is_finite() && value >= 0.0)
            }
            _ => false,
        };
        valid_identity
            && metric.observed_at_us >= sample.receive_time_us
            && metric_state_is_coherent(metric)
    })
}

fn metric_state_is_coherent(metric: &MetricSnapshot) -> bool {
    match metric.availability {
        ObservationAvailability::Authoritative => metric.value.is_some(),
        ObservationAvailability::Warming | ObservationAvailability::Unavailable => {
            metric.value.is_none()
        }
        ObservationAvailability::Partial | ObservationAvailability::Stale => true,
    }
}

pub(super) fn decode_metrics(
    cursor: &mut RecordCursor<'_>,
    payload: ObservationPayload,
) -> Result<Box<[MetricSnapshot]>, String> {
    if cursor.remaining() == 0 {
        return Ok(Box::new([]));
    }
    if cursor.take(2)? != METRIC_SUFFIX {
        return Err("unknown observation metric suffix".to_owned());
    }
    let count = usize::from(cursor.u8()?);
    let mut metrics = Vec::with_capacity(count);
    for _ in 0..count {
        let metric = MetricId::from_code(cursor.u16()?).map_err(code_error)?;
        let formula = FormulaId::from_code(cursor.u16()?).map_err(code_error)?;
        let unit = MeasurementUnit::from_code(cursor.text()?)
            .map_err(|error| format!("invalid observation metric unit: {error:?}"))?;
        let identity =
            MetricIdentity::new(metric, formula, unit, cursor.u64()?).map_err(code_error)?;
        let present = cursor.boolean()?;
        let value = cursor.f64()?;
        if (super::positioning::is_payload(payload)
            || super::top_account::is_payload(payload)
            || super::top_position::is_payload(payload))
            && !present
            && value.to_bits() != 0
        {
            return Err("hidden absent global-account metric value".into());
        }
        let observed_at_us = cursor.u64()?;
        let availability = ObservationAvailability::from_code(cursor.u8()?).map_err(code_error)?;
        let limitation_count = usize::from(cursor.u8()?);
        let mut limitations = Vec::with_capacity(limitation_count);
        for _ in 0..limitation_count {
            limitations.push(LimitationCode::from_code(cursor.u16()?).map_err(code_error)?);
        }
        metrics.push(MetricSnapshot {
            identity,
            value: present.then_some(value),
            observed_at_us,
            availability,
            limitations: LimitationSet::from_codes(limitations),
        });
    }
    Ok(metrics.into_boxed_slice())
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid observation metric identity: {error:?}")
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend(value.to_le_bytes());
}

fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}

fn push_f64(output: &mut Vec<u8>, value: f64) {
    output.extend(value.to_bits().to_le_bytes());
}

fn push_text(output: &mut Vec<u8>, value: &str) -> Result<(), String> {
    output.push(u8::try_from(value.len()).map_err(|_| "observation metric unit too long")?);
    output.extend(value.as_bytes());
    Ok(())
}
