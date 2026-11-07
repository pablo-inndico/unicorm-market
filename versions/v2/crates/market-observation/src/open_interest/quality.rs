use crate::{
    IdentityProvenance, LimitationCode, LimitationSet, MarketFamily, ObservationAvailability,
    ObservationFamily, SourceRoute, VenueId,
};

use super::contract::{OpenInterestLatencyQuality, OpenInterestSourceQuality};

const CURRENT_REQUEST_LATENCY_RETENTION: u64 = 512;

pub(super) fn is_semantically_valid(value: OpenInterestSourceQuality) -> bool {
    let expected = match value.family {
        ObservationFamily::CurrentOpenInterest => (
            SourceRoute::CurrentOpenInterest,
            IdentityProvenance::CompatibilityRoute,
        ),
        ObservationFamily::HistoricalOpenInterest => (
            SourceRoute::HistoricalOpenInterest,
            IdentityProvenance::PayloadVerified,
        ),
        _ => return false,
    };
    let source = value.identity.source;
    source.venue == VenueId::Binance
        && source.market_family == MarketFamily::UsdM
        && source.route == expected.0
        && source.provenance == expected.1
        && source.source_generation > 0
        && value.queue_depth <= value.queue_high_water
        && value.queue_high_water <= value.queue_capacity
        && latency_is_valid(value.request_latency)
        && match value.family {
            ObservationFamily::CurrentOpenInterest => current_is_valid(value),
            ObservationFamily::HistoricalOpenInterest => historical_is_valid(value),
            _ => false,
        }
}

fn current_is_valid(value: OpenInterestSourceQuality) -> bool {
    if current_start_failure_is_valid(value) {
        return true;
    }
    let Some(classified_requests) = value
        .samples
        .checked_add(value.rate_limits)
        .and_then(|total| total.checked_add(value.failures))
    else {
        return false;
    };
    let Ok(latency_count) = u64::try_from(value.request_latency.count) else {
        return false;
    };
    if value.samples > value.requests
        || value.dropped_outputs > value.samples
        || value.queue_capacity == 0
        || value.observed_cadence_us == Some(0)
        || latency_count != value.requests.min(CURRENT_REQUEST_LATENCY_RETENTION)
        || value.request_latency.rejected_samples != 0
        || value.requests != classified_requests
        || value
            .limitations
            .contains(LimitationCode::SourceStartFailed)
    {
        return false;
    }
    match value.samples {
        0 if value.observed_cadence_us.is_some() => return false,
        2.. if value.observed_cadence_us.is_none() => return false,
        _ => {}
    }
    if value.samples > 0 && value.queue_high_water == 0 {
        return false;
    }
    let mut expected = LimitationSet::default();
    if value.dropped_outputs > 0 {
        expected.insert(LimitationCode::AdmissionLoss);
    }
    if value.rate_limits > 0 {
        expected.insert(LimitationCode::RateLimited);
    }
    if value.failures > 0
        || (value.availability == ObservationAvailability::Unavailable && value.rate_limits > 0)
    {
        expected.insert(LimitationCode::SourceUnavailable);
    }
    if value.limitations != expected {
        return false;
    }
    match value.availability {
        ObservationAvailability::Warming => value.samples == 0 && expected.is_empty(),
        ObservationAvailability::Authoritative => value.samples > 0 && expected.is_empty(),
        ObservationAvailability::Partial => value.samples > 0 && !expected.is_empty(),
        ObservationAvailability::Unavailable => {
            expected.contains(LimitationCode::SourceUnavailable)
                && (value.failures > 0 || value.rate_limits > 0)
        }
        ObservationAvailability::Stale => false,
    }
}

fn current_start_failure_is_valid(value: OpenInterestSourceQuality) -> bool {
    value.availability == ObservationAvailability::Unavailable
        && value.samples == 0
        && value.requests == 0
        && value.rate_limits == 0
        && value.failures == 1
        && value.dropped_outputs == 0
        && value.queue_capacity == 0
        && value.queue_depth == 0
        && value.queue_high_water == 0
        && value.backoff_us == 0
        && value.observed_cadence_us.is_none()
        && value.request_latency == OpenInterestLatencyQuality::default()
        && value.limitations
            == LimitationSet::from_codes([
                LimitationCode::SourceStartFailed,
                LimitationCode::SourceUnavailable,
            ])
}

fn historical_is_valid(value: OpenInterestSourceQuality) -> bool {
    if historical_start_failure_is_valid(value) {
        return true;
    }
    let dropped_bound = value.requests.checked_mul(30);
    if value.samples != 0
        || !value.limitations.contains(LimitationCode::DatasetOnly)
        || value.request_latency != OpenInterestLatencyQuality::default()
        || value.observed_cadence_us.is_some()
        || value.rate_limits > value.requests
        || (value.requests > 0 && value.queue_capacity == 0)
        || (value.rate_limits > 0) != value.limitations.contains(LimitationCode::RateLimited)
        || value.failures > 0
        || dropped_bound.is_none_or(|bound| value.dropped_outputs > bound)
        || (value.dropped_outputs > 0) != value.limitations.contains(LimitationCode::AdmissionLoss)
        || value
            .limitations
            .contains(LimitationCode::SourceStartFailed)
        || (value.limitations.contains(LimitationCode::SourceSaturated)
            && !value.limitations.contains(LimitationCode::AdmissionLoss))
    {
        return false;
    }
    let allowed = [
        LimitationCode::DatasetOnly,
        LimitationCode::AdmissionLoss,
        LimitationCode::RateLimited,
        LimitationCode::SourceSaturated,
        LimitationCode::SourceUnavailable,
    ];
    if value
        .limitations
        .iter()
        .any(|limitation| !allowed.contains(&limitation))
    {
        return false;
    }
    match value.availability {
        ObservationAvailability::Warming => {
            value.limitations == LimitationSet::from_codes([LimitationCode::DatasetOnly])
                && value.failures == 0
                && value.requests <= 1
        }
        ObservationAvailability::Authoritative => {
            value.limitations == LimitationSet::from_codes([LimitationCode::DatasetOnly])
                && value.failures == 0
                && value.requests > 0
        }
        ObservationAvailability::Partial => {
            !value
                .limitations
                .contains(LimitationCode::SourceUnavailable)
                && value.failures == 0
                && value.requests > 0
                && (value.limitations.contains(LimitationCode::AdmissionLoss)
                    || value.limitations.contains(LimitationCode::RateLimited)
                    || value.limitations.contains(LimitationCode::SourceSaturated))
        }
        ObservationAvailability::Unavailable => {
            value.requests > 0
                && (value.limitations.contains(LimitationCode::RateLimited)
                    || value
                        .limitations
                        .contains(LimitationCode::SourceUnavailable))
        }
        ObservationAvailability::Stale => false,
    }
}

fn historical_start_failure_is_valid(value: OpenInterestSourceQuality) -> bool {
    value.availability == ObservationAvailability::Unavailable
        && value.samples == 0
        && value.requests == 0
        && value.rate_limits == 0
        && value.failures == 1
        && value.dropped_outputs == 0
        && value.queue_capacity == 0
        && value.queue_depth == 0
        && value.queue_high_water == 0
        && value.backoff_us == 0
        && value.observed_cadence_us.is_none()
        && value.request_latency == OpenInterestLatencyQuality::default()
        && value.limitations
            == LimitationSet::from_codes([
                LimitationCode::DatasetOnly,
                LimitationCode::SourceStartFailed,
            ])
}

fn latency_is_valid(value: OpenInterestLatencyQuality) -> bool {
    let ordered = [value.p50_us, value.p95_us, value.p99_us, value.max_us];
    if value.count == 0 {
        return value.current_us.is_none() && ordered.iter().all(Option::is_none);
    }
    value.current_us.is_some()
        && ordered.iter().all(Option::is_some)
        && ordered
            .into_iter()
            .flatten()
            .zip(ordered.into_iter().flatten().skip(1))
            .all(|(left, right)| left <= right)
        && value.current_us <= value.max_us
}
