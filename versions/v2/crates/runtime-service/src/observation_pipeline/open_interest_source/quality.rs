use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode, MarketFamily, Observation,
    ObservationAvailability, ObservationFamily, ObservationHeader, ObservationPayload,
    OpenInterestLatencyQuality, OpenInterestSourceQuality, PairIdentity, ProviderSampleIdentity,
    SourceIdentity, SourceRoute, TypedObservation, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn identity(
    settings: &SharedSettingsSnapshot,
    family: ObservationFamily,
    generation: u64,
    sequence: u64,
    observed_at_us: u64,
) -> Option<ProviderSampleIdentity> {
    let (route, provenance) = match family {
        ObservationFamily::CurrentOpenInterest => (
            SourceRoute::CurrentOpenInterest,
            IdentityProvenance::CompatibilityRoute,
        ),
        ObservationFamily::HistoricalOpenInterest => (
            SourceRoute::HistoricalOpenInterest,
            IdentityProvenance::PayloadVerified,
        ),
        _ => return None,
    };
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new(settings.pair().as_str()).ok()?,
            route,
            provenance,
            generation,
            settings.revision(),
            settings.fingerprint(),
        ),
        sequence,
        observed_at_us,
        observed_at_us,
    )
    .ok()
}

pub(super) fn observation(quality: OpenInterestSourceQuality) -> Option<TypedObservation> {
    quality.is_semantically_valid().then(|| {
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                quality.family,
                quality.identity,
                quality.limitations.iter(),
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        )
    })
}

pub(in crate::observation_pipeline) fn map_current_open_interest_quality(
    status: &v2_market_data_binance::OpenInterestStatus,
    settings: &SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    observed_at_us: u64,
) -> Option<TypedObservation> {
    let mut limitations = Vec::new();
    if status.drops > 0 {
        limitations.push(LimitationCode::AdmissionLoss);
    }
    if status.rate_limits > 0 {
        limitations.push(LimitationCode::RateLimited);
    }
    if status.failures > 0 || status.unavailable_reason.is_some() {
        limitations.push(LimitationCode::SourceUnavailable);
    }
    let availability = if status.unavailable_reason.is_some() {
        ObservationAvailability::Unavailable
    } else if status.samples == 0 {
        ObservationAvailability::Warming
    } else if limitations.is_empty() {
        ObservationAvailability::Authoritative
    } else {
        ObservationAvailability::Partial
    };
    let latency = status.request_latency;
    let requests = status
        .samples
        .checked_add(status.rate_limits)?
        .checked_add(status.failures)?;
    observation(OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity: identity(
            settings,
            ObservationFamily::CurrentOpenInterest,
            generation,
            sequence,
            observed_at_us,
        )?,
        samples: status.samples,
        requests,
        rate_limits: status.rate_limits,
        failures: status.failures,
        queue_capacity: status.channel_capacity,
        queue_depth: status.channel_depth,
        queue_high_water: status.channel_high_water,
        dropped_outputs: status.drops,
        backoff_us: status.backoff_us,
        observed_cadence_us: status.last_observed_cadence_us,
        request_latency: OpenInterestLatencyQuality {
            current_us: latency.current_us,
            count: latency.count,
            p50_us: latency.p50_us,
            p95_us: latency.p95_us,
            p99_us: latency.p99_us,
            max_us: latency.max_us,
            rejected_samples: latency.rejected_samples,
        },
        availability,
        limitations: v2_market_observation::LimitationSet::from_codes(limitations),
    })
}

pub(in crate::observation_pipeline) fn map_current_start_failure_quality(
    settings: &SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    observed_at_us: u64,
) -> Option<TypedObservation> {
    let limitations = v2_market_observation::LimitationSet::from_codes([
        LimitationCode::SourceStartFailed,
        LimitationCode::SourceUnavailable,
    ]);
    observation(OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity: identity(
            settings,
            ObservationFamily::CurrentOpenInterest,
            generation.max(1),
            sequence,
            observed_at_us,
        )?,
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 1,
        queue_capacity: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Unavailable,
        limitations,
    })
}

pub(in crate::observation_pipeline) fn map_history_quality(
    status: &super::supervisor::HistorySupervisorStatus,
    settings: &SharedSettingsSnapshot,
    sequence: u64,
    observed_at_us: u64,
) -> Option<TypedObservation> {
    use v2_market_data_binance::SampledWorkerState;
    if !status.enabled
        || !status
            .settings
            .as_ref()
            .is_some_and(|applied| std::sync::Arc::ptr_eq(applied, settings))
    {
        return None;
    }
    let worker = status.worker.as_ref();
    let mut limitations = vec![LimitationCode::DatasetOnly];
    if status.start_failed {
        limitations.push(LimitationCode::SourceStartFailed);
    }
    if status.rate_limits > 0 {
        limitations.push(LimitationCode::RateLimited);
    }
    if status.dropped_rows > 0 {
        limitations.push(LimitationCode::AdmissionLoss);
    }
    if let Some(worker) = worker {
        match worker.worker.state {
            SampledWorkerState::RateLimited => {}
            SampledWorkerState::Saturated => limitations.push(LimitationCode::SourceSaturated),
            SampledWorkerState::Unavailable | SampledWorkerState::Stopped => {
                limitations.push(LimitationCode::SourceUnavailable)
            }
            SampledWorkerState::Starting | SampledWorkerState::Healthy => {}
        }
    }
    let availability = if status.start_failed {
        ObservationAvailability::Unavailable
    } else {
        match worker.map(|worker| worker.worker.state) {
            None | Some(SampledWorkerState::Starting) if limitations.len() == 1 => {
                ObservationAvailability::Warming
            }
            Some(SampledWorkerState::Starting) => ObservationAvailability::Partial,
            None => ObservationAvailability::Unavailable,
            Some(SampledWorkerState::Healthy) if limitations.len() == 1 => {
                ObservationAvailability::Authoritative
            }
            Some(SampledWorkerState::Healthy | SampledWorkerState::Saturated) => {
                ObservationAvailability::Partial
            }
            Some(
                SampledWorkerState::Unavailable
                | SampledWorkerState::RateLimited
                | SampledWorkerState::Stopped,
            ) => ObservationAvailability::Unavailable,
        }
    };
    let source = worker.map(|worker| &worker.worker);
    observation(OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity: identity(
            settings,
            ObservationFamily::HistoricalOpenInterest,
            status.generation.max(1),
            sequence,
            observed_at_us,
        )?,
        samples: 0,
        requests: status.requests,
        rate_limits: status.rate_limits,
        failures: u64::from(status.start_failed),
        queue_capacity: worker.map_or(0, |value| value.queue_capacity),
        queue_depth: source.map_or(0, |value| value.queue_depth),
        queue_high_water: source.map_or(0, |value| value.queue_high_water),
        dropped_outputs: status.dropped_rows,
        backoff_us: source.map_or(0, |value| value.backoff_us),
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability,
        limitations: v2_market_observation::LimitationSet::from_codes(limitations),
    })
}
