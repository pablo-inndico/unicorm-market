//! Normalize F3 once from its bound request, never from a later Settings identity.
use super::*;
use v2_market_data_binance::{
    SampledWorkerReason as R, SampledWorkerState as S, SampledWorkerStatus,
};
use v2_market_observation::{
    IdentityProvenance as I, LimitationSet, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload as P, PairIdentity, ProviderSampleIdentity,
    SampledSourceReason as Reason, SourceIdentity, SourceRoute, TypedObservation, VenueId,
    positioning::top_position::{
        TopTraderPositionRatioDetails,
        quality::{
            TopTraderPositionQuality as Quality, TopTraderPositionQualityKind as K,
            TopTraderPositionSamplerTelemetry,
        },
    },
};
fn matches(request: Request, s: &SharedSettingsSnapshot) -> bool {
    s.schema_version() >= 9
        && request.source_revision == s.revision()
        && request.source_fingerprint == s.fingerprint()
        && request.market_family == FuturesMarketFamily::UsdM
        && request.symbol.as_str() == s.candidate().pair().as_str()
        && request.period_us == TOP_TRADER_POSITION_PERIOD_US
        && request.sampler_generation > 0
        && request.request_sequence > 0
        && matches!(request.access,v2_market_data_binance::positioning::TopTraderPositionAccess::Ready{rotation_generation} if rotation_generation>0)
}
fn quality(kind: K, assessment: u64, now: u64) -> Quality {
    Quality {
        assessment_sequence: assessment,
        assessed_at_us: now,
        kind,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    }
}
fn wrap(
    s: &SharedSettingsSnapshot,
    generation: u64,
    provenance: I,
    payload: P,
    times: (u64, u64),
    limits: LimitationSet,
) -> Option<TypedObservation> {
    if generation == 0 || s.revision() == 0 {
        return None;
    }
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(s.candidate().pair().as_str()).ok()?,
        SourceRoute::TopTraderPositionRatio,
        provenance,
        generation,
        s.revision(),
        s.fingerprint(),
    );
    let header = ObservationHeader::new(
        payload.data_class(),
        ObservationFamily::TopTraderPositionRatio,
        ProviderSampleIdentity::new(source, 0, times.0, times.1).ok()?,
        limits.iter(),
    );
    let valid = match payload {
        P::TopTraderPositionRatioDetails(v) => v.matches_header(&header),
        P::TopTraderPositionQuality(v) => v.matches_header(&header),
        _ => false,
    };
    valid.then_some(Observation::new(header, payload))
}
fn wrap_quality(
    s: &SharedSettingsSnapshot,
    generation: u64,
    q: Quality,
) -> Option<TypedObservation> {
    if s.schema_version() < 9 && q.kind != K::PolicyUpgradeRequired {
        return None;
    }
    wrap(
        s,
        generation,
        I::RouteConfigured,
        P::TopTraderPositionQuality(q),
        (q.assessed_at_us, q.assessed_at_us),
        q.limitations(),
    )
}
pub(in crate::observation_pipeline) fn response(
    r: Response,
    s: &SharedSettingsSnapshot,
    assessment: u64,
    now: u64,
) -> Option<TypedObservation> {
    let request = top_position_response_request(&r);
    if !matches(request, s) {
        return None;
    }
    match r {
        Response::Reported(v) => {
            if v.received_at_us > now {
                return None;
            }
            let details = TopTraderPositionRatioDetails {
                long_short_ratio: v.long_short_ratio,
                long_position_fraction: v.long_position_fraction,
                short_position_fraction: v.short_position_fraction,
                period_us: request.period_us,
                period_end_us: v.period_end_us,
                request_started_us: v.request_started_us,
                request_sequence: request.request_sequence,
            };
            wrap(
                s,
                request.sampler_generation,
                I::PayloadVerified,
                P::TopTraderPositionRatioDetails(details),
                (v.period_end_us, v.received_at_us),
                LimitationSet::default(),
            )
        }
        Response::NotReported {
            request_started_us,
            received_at_us,
            ..
        } => {
            let mut q = quality(K::ProviderNotReported, assessment, now);
            q.request_sequence = Some(request.request_sequence);
            q.request_started_us = Some(request_started_us);
            q.received_at_us = Some(received_at_us);
            wrap_quality(s, request.sampler_generation, q)
        }
    }
}
pub(in crate::observation_pipeline) fn notice(
    n: &CustodiedNotice,
    assessment: u64,
    now: u64,
) -> Option<TypedObservation> {
    if !matches(n.request, &n.settings) {
        return None;
    }
    let mut q = quality(K::Protocol, assessment, now);
    q.request_sequence = Some(n.request.request_sequence);
    match n.outcome {
        CustodyOutcome::Failed(request, cause) => {
            if request != n.request {
                return None;
            }
            q.kind = match cause {
                TopTraderPositionRequestFailure::Cancelled => K::Cancelled,
                TopTraderPositionRequestFailure::Dns => K::Dns,
                TopTraderPositionRequestFailure::Timeout => K::Timeout,
                TopTraderPositionRequestFailure::Transport => K::Transport,
                TopTraderPositionRequestFailure::Protocol => K::Protocol,
                TopTraderPositionRequestFailure::RateLimited => K::RateLimited,
                TopTraderPositionRequestFailure::Oversized => K::Oversized,
                TopTraderPositionRequestFailure::Parse => K::Parse,
                TopTraderPositionRequestFailure::AccessRejected {
                    rotation_generation,
                } => {
                    if n.request.access
                        != (v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
                            rotation_generation,
                        })
                    {
                        return None;
                    }
                    K::AccessRejected
                }
            };
        }
        CustodyOutcome::Refused(r, cause) => {
            if top_position_response_request(&r) != n.request {
                return None;
            }
            q.kind = match cause {
                TopTraderPositionOutputRefusal::Full => K::OutputSaturated,
                TopTraderPositionOutputRefusal::Disconnected => K::OutputDisconnected,
                TopTraderPositionOutputRefusal::AccountingUnavailable => K::AccountingUnavailable,
                TopTraderPositionOutputRefusal::ShutdownRetired => K::ShutdownRetired,
            };
            let (start, received, end) = match r {
                Response::Reported(v) => (
                    v.request_started_us,
                    v.received_at_us,
                    Some(v.period_end_us),
                ),
                Response::NotReported {
                    request_started_us,
                    received_at_us,
                    ..
                } => (request_started_us, received_at_us, None),
            };
            q.request_started_us = Some(start);
            q.received_at_us = Some(received);
            q.period_end_us = end;
        }
    }
    wrap_quality(&n.settings, n.request.sampler_generation, q)
}
pub(in crate::observation_pipeline) fn status(
    v: &SampledWorkerStatus,
    s: &SharedSettingsSnapshot,
    assessment: u64,
    now: u64,
) -> Option<TypedObservation> {
    if v.family != "top-trader-position-ratio" {
        return None;
    }
    let kind = match (v.state, v.reason) {
        (S::Starting, R::None) => K::Starting,
        (S::Healthy, R::None) => K::Healthy,
        (S::Stopped, R::None) => K::Stopped,
        (S::RateLimited, R::RateLimited) => K::SamplerRateLimited,
        (S::Saturated, R::OutputSaturated) => K::SamplerSaturated,
        (S::Unavailable, _) => K::SamplerUnavailable,
        _ => return None,
    };
    let mut q = quality(kind, assessment, now);
    q.sampler_reason = match kind {
        K::SamplerRateLimited => Some(Reason::RateLimited),
        K::SamplerSaturated => Some(Reason::OutputSaturated),
        K::SamplerUnavailable => Some(match v.reason {
            R::RuntimeStartFailed => Reason::RuntimeStartFailed,
            R::Dns => Reason::Dns,
            R::Timeout => Reason::Timeout,
            R::Transport => Reason::Transport,
            R::Protocol | R::None => Reason::Protocol,
            R::ResponseOversized => Reason::ResponseOversized,
            R::Parse => Reason::Parse,
            _ => return None,
        }),
        _ => None,
    };
    q.telemetry = Some(TopTraderPositionSamplerTelemetry {
        last_request_sequence: v.request_sequence,
        requests: v.requests,
        rate_limits: v.rate_limits,
        queue_capacity: super::factory::OUTPUT_CAPACITY,
        queue_depth: v.queue_depth,
        queue_high_water: v.queue_high_water,
        dropped_outputs: v.dropped_outputs,
        backoff_us: v.backoff_us,
    });
    wrap_quality(s, v.sampler_generation, q)
}
pub(in crate::observation_pipeline) fn simple(
    s: &SharedSettingsSnapshot,
    generation: u64,
    assessment: u64,
    now: u64,
    kind: K,
    unknown: u64,
) -> Option<TypedObservation> {
    let mut q = quality(kind, assessment, now);
    q.unknown_lineage_overflows = unknown;
    wrap_quality(s, generation, q)
}
