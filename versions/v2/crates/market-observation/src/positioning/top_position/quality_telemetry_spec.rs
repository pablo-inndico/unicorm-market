use super::spec::{quality, telemetry};
use super::*;
use TopTraderPositionQualityKind as K;

fn empty_telemetry() -> TopTraderPositionSamplerTelemetry {
    TopTraderPositionSamplerTelemetry {
        last_request_sequence: 0,
        requests: 0,
        rate_limits: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
    }
}
#[test]
fn an_empty_startup_cannot_claim_a_queued_output_before_any_request() {
    let q = TopTraderPositionQuality {
        telemetry: Some(empty_telemetry()),
        ..quality(K::Starting)
    };
    assert!(q.is_valid());
    let mut invalid = q;
    let t = invalid.telemetry.as_mut().unwrap();
    t.queue_depth = 1;
    t.queue_high_water = 1;
    assert!(!invalid.is_valid(), "one output requires an issued request");
}
#[test]
fn request_dependent_unavailability_requires_an_issued_request_but_startup_does_not() {
    for reason in [
        SampledSourceReason::StartFailed,
        SampledSourceReason::RuntimeStartFailed,
        SampledSourceReason::Protocol,
        SampledSourceReason::WorkerDisconnected,
    ] {
        let q = TopTraderPositionQuality {
            sampler_reason: Some(reason),
            telemetry: Some(empty_telemetry()),
            ..quality(K::SamplerUnavailable)
        };
        assert!(q.is_valid(), "{reason:?} zero-request boundary");
    }
    for reason in [
        SampledSourceReason::ProviderNotReported,
        SampledSourceReason::Dns,
        SampledSourceReason::Timeout,
        SampledSourceReason::Transport,
        SampledSourceReason::ResponseOversized,
        SampledSourceReason::Parse,
    ] {
        let q = TopTraderPositionQuality {
            sampler_reason: Some(reason),
            telemetry: Some(empty_telemetry()),
            ..quality(K::SamplerUnavailable)
        };
        assert!(!q.is_valid(), "{reason:?} requires a request");
    }
}
#[test]
fn dropped_output_history_keeps_its_full_peak_after_any_state_transition() {
    for (kind, reason) in [
        (
            K::SamplerSaturated,
            Some(SampledSourceReason::OutputSaturated),
        ),
        (
            K::SamplerRateLimited,
            Some(SampledSourceReason::RateLimited),
        ),
        (K::SamplerUnavailable, Some(SampledSourceReason::Timeout)),
        (K::Healthy, None),
    ] {
        let mut t = telemetry();
        if kind == K::Healthy {
            t.backoff_us = 0;
        }
        let q = TopTraderPositionQuality {
            telemetry: Some(t),
            sampler_reason: reason,
            ..quality(kind)
        };
        assert!(q.is_valid());
        let mut invalid = q;
        invalid.telemetry.as_mut().unwrap().queue_high_water = 3;
        invalid.telemetry.as_mut().unwrap().queue_depth = 0;
        assert!(
            !invalid.is_valid(),
            "historical Full refusal requires a full peak: {kind:?}"
        );
    }
}
#[test]
fn counters_cannot_reuse_one_request_for_distinct_histories() {
    let mut t = telemetry();
    t.backoff_us = 0;
    t.requests = 33;
    t.last_request_sequence = 33;
    let q = TopTraderPositionQuality {
        telemetry: Some(t),
        ..quality(K::Healthy)
    };
    assert!(
        !q.is_valid(),
        "peak32 plus one drop plus one429 exceeds33 requests"
    );
    let mut invalid = q;
    let t = invalid.telemetry.as_mut().unwrap();
    t.requests = u64::MAX;
    t.last_request_sequence = u64::MAX;
    t.dropped_outputs = u64::MAX;
    t.rate_limits = u64::MAX;
    assert!(!invalid.is_valid(), "counter lower bound cannot wrap");
}
#[test]
fn local_ordinal_matches_issued_request_count() {
    let mut t = empty_telemetry();
    t.requests = 2;
    t.last_request_sequence = 1;
    assert!(
        !TopTraderPositionQuality {
            telemetry: Some(t),
            ..quality(K::Healthy)
        }
        .is_valid()
    );
}
