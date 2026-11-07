use super::super::{factory, fixture};
use super::*;
use v2_market_data_binance::{
    SampledWorkerReason as R, SampledWorkerState as S, positioning::GlobalAccountRatioSample,
};
use v2_market_observation::{DataClass, ObservationPayload};
fn reported(request: Request) -> Response {
    Response::Reported(GlobalAccountRatioSample {
        request,
        long_short_ratio: 2.5,
        long_account_fraction: 0.2,
        short_account_fraction: 0.4,
        period_end_us: 100,
        request_started_us: 109,
        received_at_us: 110,
    })
}
#[test]
fn external_configuration_uses_canonical_full_settings_and_zero_seed_ordinal() {
    let (port, s) = fixture::settings();
    let mut c = s.candidate().clone();
    c.set_pair("ETHUSDT").unwrap();
    c.observation_policy.global_account_ratio_poll_us = 900_000_000;
    c.observation_policy.global_account_ratio_stale_after_us = 1_200_000_000;
    c.recovery_backoff_us = 500_000;
    c.leverage = 4.0;
    let s = port.apply(c).unwrap();
    let config = factory::configuration(&s, 7).unwrap();
    assert_eq!(config.request.symbol.as_str(), "ETHUSDT");
    assert_eq!(config.poll_interval_us, 900_000_000);
    assert_eq!(config.recovery_backoff_us, 500_000);
    assert_eq!(config.request.period_us, GLOBAL_ACCOUNT_PERIOD_US);
    assert_eq!(config.request.request_sequence, 0);
    assert_eq!(
        (
            config.request.source_revision,
            config.request.source_fingerprint
        ),
        (s.revision(), s.fingerprint())
    );
    assert!(factory::configuration(&s, 0).is_err());
}
#[test]
fn reported_values_keep_original_provenance_and_empty_receipt_has_no_value() {
    let (_, s) = fixture::settings();
    let custody = PositioningCustody::new(s.clone(), 3).unwrap();
    let req = fixture::bound(&custody, 1);
    let fact = response(reported(req), &s, 1, 120).unwrap();
    assert_eq!(fact.header.sample.provider_sequence, 0);
    assert_eq!(
        fact.header.sample.source.settings_fingerprint,
        s.fingerprint()
    );
    let ObservationPayload::GlobalAccountRatioDetails(v) = fact.payload else {
        panic!("reported fact required")
    };
    assert_eq!(
        (
            v.long_short_ratio,
            v.long_account_fraction,
            v.short_account_fraction
        ),
        (2.5, 0.2, 0.4)
    );
    let empty = response(fixture::response(req), &s, 2, 3_000_001).unwrap();
    let ObservationPayload::GlobalAccountQuality(q) = empty.payload else {
        panic!("empty is quality")
    };
    assert_eq!(q.kind, K::ProviderNotReported);
    assert_eq!(q.request_sequence, Some(1));
    assert_eq!(q.received_at_us, Some(3_000_000));
    assert_eq!(q.period_end_us, None);
}
#[test]
fn scope_and_clock_errors_are_rejected_instead_of_restamped() {
    let (port, s) = fixture::settings();
    let custody = PositioningCustody::new(s.clone(), 3).unwrap();
    let req = fixture::bound(&custody, 1);
    let mut c = s.candidate().clone();
    c.leverage = 5.0;
    let next = port.apply(c).unwrap();
    assert!(response(reported(req), &next, 1, 120).is_none());
    assert!(response(reported(req), &s, 1, 109).is_none());
    let mut wrong = req;
    wrong.symbol = AdapterPairIdentity::new("ETHUSDT").unwrap();
    assert!(response(reported(wrong), &s, 1, 120).is_none());
}
#[test]
fn failed_request_and_refusal_preserve_exact_optional_clocks() {
    let (_, s) = fixture::settings();
    let custody = PositioningCustody::new(s.clone(), 3).unwrap();
    let req = fixture::bound(&custody, 1);
    let n = CustodiedNotice {
        settings: s.clone(),
        request: req,
        outcome: CustodyOutcome::Failed(req, GlobalAccountRequestFailure::Timeout),
    };
    let mapped = notice(&n, 1, 120).unwrap();
    let ObservationPayload::GlobalAccountQuality(q) = mapped.payload else {
        panic!()
    };
    assert_eq!(q.kind, K::Timeout);
    assert_eq!((q.request_started_us, q.received_at_us), (None, None));
    let n = CustodiedNotice {
        settings: s,
        request: req,
        outcome: CustodyOutcome::Refused(reported(req), GlobalAccountOutputRefusal::Full),
    };
    let mapped = notice(&n, 2, 120).unwrap();
    let ObservationPayload::GlobalAccountQuality(q) = mapped.payload else {
        panic!()
    };
    assert_eq!(q.kind, K::OutputSaturated);
    assert_eq!(
        (q.request_started_us, q.received_at_us, q.period_end_us),
        (Some(109), Some(110), Some(100))
    );
}
#[test]
fn unbound_sampler_telemetry_keeps_backoff_without_claiming_bound_request() {
    let (_, s) = fixture::settings();
    let status_value = SampledWorkerStatus {
        family: "global-account-ratio",
        state: S::RateLimited,
        reason: R::RateLimited,
        source_revision: s.revision(),
        source_fingerprint: s.fingerprint(),
        sampler_generation: 3,
        request_sequence: 1,
        requests: 1,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 750_000,
        unavailable_reason: Some("not copied".into()),
    };
    let mapped = status(&status_value, &s, 1, 120).unwrap();
    assert_eq!(mapped.header.data_class, DataClass::QualityMetadata);
    let ObservationPayload::GlobalAccountQuality(q) = mapped.payload else {
        panic!()
    };
    assert_eq!(q.kind, K::SamplerRateLimited);
    assert_eq!(q.request_sequence, None);
    assert_eq!(q.telemetry.unwrap().backoff_us, 750_000);
    assert!(simple(&s, 3, 2, 120, K::UnknownLineage, 1).is_some());
}
