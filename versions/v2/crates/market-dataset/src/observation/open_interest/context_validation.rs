//! O1 selected-input validation; byte encoding remains in its existing owner.
use super::{OpenInterestRecordContext, payload_requires_context};
use v2_market_observation::{
    MetricSnapshot, ObservationPayload, OpenInterestApplyOutcome, OpenInterestMetricInputs,
    ProviderSampleIdentity, SourceRoute,
};
pub(in crate::observation) fn context_is_valid(
    payload: ObservationPayload,
    sample: ProviderSampleIdentity,
    metrics: &[MetricSnapshot],
    context: Option<OpenInterestRecordContext>,
) -> bool {
    if !payload_requires_context(payload) {
        return context.is_none();
    }
    let Some(context) = context else {
        return matches!(payload, ObservationPayload::CurrentOpenInterest { .. })
            && metrics.is_empty();
    };
    if !matches!(payload, ObservationPayload::CurrentOpenInterest { .. }) {
        return metrics.is_empty()
            && context.outcome == OpenInterestApplyOutcome::Ignored
            && context.relative_inputs.is_none()
            && context.marked_inputs.is_none();
    }
    if metrics
        .iter()
        .any(|metric| metric.identity.window_us != context.metric_window_us)
    {
        return false;
    }
    // Only the validated marked-metric contract supplies an owner assessment.
    let assessed_at = metrics
        .get(1)
        .filter(|_| super::super::metric_codec::validate_metrics(payload, sample, metrics))
        .map_or(sample.receive_time_us, |metric| metric.observed_at_us);
    assessed_at >= sample.receive_time_us
        && inputs_are_valid(
            context.relative_inputs,
            sample,
            false,
            sample.receive_time_us,
        )
        && inputs_are_valid(context.marked_inputs, sample, true, assessed_at)
}

fn inputs_are_valid(
    inputs: Option<OpenInterestMetricInputs>,
    current: ProviderSampleIdentity,
    marked: bool,
    assessed_at_us: u64,
) -> bool {
    let Some(inputs) = inputs else {
        return true;
    };
    if inputs.current != current {
        return false;
    }
    let previous_valid = inputs.previous.is_none_or(|previous| {
        previous.source == current.source
            && previous.provider_sequence < current.provider_sequence
            && previous.receive_time_us < current.receive_time_us
    });
    let mark_valid = inputs.mark.is_none_or(|mark| {
        mark.source.venue == current.source.venue
            && mark.source.market_family == current.source.market_family
            && mark.source.pair == current.source.pair
            && mark.source.settings_revision == current.source.settings_revision
            && mark.source.settings_fingerprint == current.source.settings_fingerprint
            && mark.source.route == SourceRoute::MarkPrice
            && mark.receive_time_us <= assessed_at_us
    });
    previous_valid
        && mark_valid
        && if marked {
            inputs.previous.is_none() && inputs.mark.is_some()
        } else {
            inputs.previous.is_some() && inputs.mark.is_none()
        }
}
