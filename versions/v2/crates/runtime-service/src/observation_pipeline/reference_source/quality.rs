use v2_market_data_binance::{SampledWorkerReason, SampledWorkerState, SampledWorkerStatus};
use v2_market_observation::{
    DataClass, Observation, ObservationFamily, ObservationHeader, ObservationPayload,
    ReferenceSourceQuality, SampledSourceReason, SampledSourceState, SourceRoute,
};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{identity, plan::ReferenceFamily, supervisor::ReferenceSamplerStatus};

pub(super) fn quality_observation(
    family: ReferenceFamily,
    settings: &SharedSettingsSnapshot,
    mut status: ReferenceSamplerStatus,
) -> Option<v2_market_observation::TypedObservation> {
    if status.source_revision == 0 {
        status.source_revision = settings.revision();
        status.source_fingerprint = settings.fingerprint();
    }
    quality_value(
        settings.pair().as_str(),
        match family {
            ReferenceFamily::FundingPolicy => ObservationFamily::FundingPolicy,
            ReferenceFamily::ProviderBasis => ObservationFamily::ProviderBasis,
        },
        status,
        crate::now_us(),
    )
}

pub(super) fn quality_value(
    pair: &str,
    family: ObservationFamily,
    status: ReferenceSamplerStatus,
    observed_at_us: u64,
) -> Option<v2_market_observation::TypedObservation> {
    let route = match family {
        ObservationFamily::FundingPolicy => SourceRoute::FundingPolicy,
        ObservationFamily::ProviderBasis => SourceRoute::ProviderBasis,
        _ => return None,
    };
    let identity = identity(
        pair,
        route,
        status.sampler_generation,
        status.request_sequence,
        observed_at_us,
        observed_at_us,
        status.source_revision,
        status.source_fingerprint,
    )?;
    let limitations = status.reason.limitations();
    let quality = ReferenceSourceQuality {
        family,
        identity,
        state: status.state,
        reason: status.reason,
        requests: status.requests,
        provider_weight: status.provider_weight,
        rate_limits: status.rate_limits,
        queue_depth: status.queue_depth,
        queue_high_water: status.queue_high_water,
        dropped_outputs: status.dropped_outputs,
        backoff_us: status.backoff_us,
        limitations,
    };
    Some(Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            family,
            identity,
            limitations.iter(),
        ),
        ObservationPayload::ReferenceSourceQuality(quality),
    ))
}

pub(super) fn reference_status(status: SampledWorkerStatus) -> ReferenceSamplerStatus {
    ReferenceSamplerStatus {
        state: match status.state {
            SampledWorkerState::Starting => SampledSourceState::Starting,
            SampledWorkerState::Healthy => SampledSourceState::Healthy,
            SampledWorkerState::Unavailable => SampledSourceState::Unavailable,
            SampledWorkerState::RateLimited => SampledSourceState::RateLimited,
            SampledWorkerState::Saturated => SampledSourceState::Saturated,
            SampledWorkerState::Stopped => SampledSourceState::Stopped,
        },
        reason: match status.reason {
            SampledWorkerReason::None => SampledSourceReason::None,
            SampledWorkerReason::RuntimeStartFailed => SampledSourceReason::RuntimeStartFailed,
            SampledWorkerReason::Dns => SampledSourceReason::Dns,
            SampledWorkerReason::Timeout => SampledSourceReason::Timeout,
            SampledWorkerReason::Transport => SampledSourceReason::Transport,
            SampledWorkerReason::Protocol => SampledSourceReason::Protocol,
            SampledWorkerReason::RateLimited => SampledSourceReason::RateLimited,
            SampledWorkerReason::ResponseOversized => SampledSourceReason::ResponseOversized,
            SampledWorkerReason::Parse => SampledSourceReason::Parse,
            SampledWorkerReason::OutputSaturated => SampledSourceReason::OutputSaturated,
        },
        source_revision: status.source_revision,
        source_fingerprint: status.source_fingerprint,
        sampler_generation: status.sampler_generation,
        request_sequence: status.request_sequence,
        requests: status.requests,
        provider_weight: status.provider_weight,
        rate_limits: status.rate_limits,
        queue_depth: status.queue_depth,
        queue_high_water: status.queue_high_water,
        dropped_outputs: status.dropped_outputs,
        backoff_us: status.backoff_us,
    }
}
