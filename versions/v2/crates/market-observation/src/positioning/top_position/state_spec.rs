use super::*;
use crate::positioning::top_position::{
    TOP_TRADER_POSITION_PERIOD_US as P, TopTraderPositionRatioDetails,
    quality::{
        TopTraderPositionQuality, TopTraderPositionQualityKind as K,
        TopTraderPositionSamplerTelemetry,
    },
};
use crate::positioning::top_position::{TopTraderPositionInput, TopTraderPositionObservation};
use crate::{
    DataClass, IdentityProvenance, LimitationCode as L, MarketFamily, Observation,
    ObservationAvailability as A, ObservationFamily, ObservationHeader, PairIdentity,
    ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
fn header(
    s: &SharedSettingsSnapshot,
    generation: u64,
    quality: bool,
    e: u64,
    r: u64,
) -> ObservationHeader {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        if quality {
            IdentityProvenance::RouteConfigured
        } else {
            IdentityProvenance::PayloadVerified
        },
        generation,
        s.revision(),
        s.fingerprint(),
    );
    ObservationHeader::new(
        if quality {
            DataClass::QualityMetadata
        } else {
            DataClass::ProviderAggregateSample
        },
        ObservationFamily::TopTraderPositionRatio,
        ProviderSampleIdentity::new(source, 0, e, r).unwrap(),
        [],
    )
}
fn fact(
    s: &SharedSettingsSnapshot,
    generation: u64,
    request: u64,
    end: u64,
    r: u64,
) -> TopTraderPositionObservation {
    Observation::new(
        header(s, generation, false, end, r),
        TopTraderPositionInput::Provider(TopTraderPositionRatioDetails {
            long_short_ratio: 2.5,
            long_position_fraction: 0.2,
            short_position_fraction: 0.4,
            period_us: P,
            period_end_us: end,
            request_started_us: r - 1,
            request_sequence: request,
        }),
    )
}
fn quality(
    s: &SharedSettingsSnapshot,
    generation: u64,
    ordinal: u64,
    time: u64,
    kind: K,
    request: Option<u64>,
) -> TopTraderPositionObservation {
    let q = TopTraderPositionQuality {
        assessment_sequence: ordinal,
        assessed_at_us: time,
        kind,
        request_sequence: request,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: u64::from(kind == K::UnknownLineage),
        sampler_reason: None,
        telemetry: (kind == K::Healthy).then_some(TopTraderPositionSamplerTelemetry {
            last_request_sequence: 9,
            requests: 9,
            rate_limits: 0,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
    };
    assert!(q.is_valid());
    let mut h = header(s, generation, true, time, time);
    h.limitations = q.limitations();
    Observation::new(h, TopTraderPositionInput::Quality(q))
}
#[test]
fn healthy_without_a_provider_fact_never_grants_value_authority() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(quality(&s, 1, 1, 100, K::Healthy, None), &s, 100));
    let out = owner.snapshot(100).unwrap();
    assert!(out.latest.is_none());
    assert_ne!(out.availability, A::Authoritative);
    assert_eq!(out.reported_receipts, 0);
    assert!(Arc::ptr_eq(owner.settings_snapshot(), &s));
}
#[test]
fn provider_end_controls_freshness_and_repeated_receipts_do_not_create_periods() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 1, P, P + 10), &s, P + 10));
    assert!(owner.apply(fact(&s, 1, 2, P, P + 100), &s, P + 100));
    let budget = s
        .candidate()
        .observation_policy
        .top_trader_position_ratio_stale_after_us;
    let now = P + budget + 1;
    assert!(owner.apply(quality(&s, 1, 1, now, K::Healthy, None), &s, now));
    let out = owner.snapshot(now).unwrap();
    assert_eq!((out.reported_receipts, out.distinct_periods), (2, 1));
    assert_eq!(out.provider_age_us, Some(budget + 1));
    assert_eq!(out.receipt_age_us, Some(budget - 99));
    assert_eq!(out.availability, A::Stale);
    assert!(out.limitations.contains(L::StaleInput));
    assert_eq!(out.latest.unwrap().details.long_short_ratio, 2.5);
}
#[test]
fn bound_request_order_is_independent_of_assessment_order() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 2, P, P + 2), &s, P + 2));
    assert!(owner.apply(quality(&s, 1, 99, P + 3, K::Timeout, Some(1)), &s, P + 3));
    assert_eq!(
        owner.snapshot(P + 3).unwrap().availability,
        A::Authoritative
    );
    assert!(owner.apply(quality(&s, 1, 1, P + 4, K::Timeout, Some(3)), &s, P + 4));
    assert_eq!(owner.snapshot(P + 4).unwrap().availability, A::Unavailable);
    assert!(owner.apply(quality(&s, 1, 100, P + 5, K::Healthy, None), &s, P + 5));
    assert_eq!(owner.snapshot(P + 5).unwrap().availability, A::Unavailable);
    assert!(!owner.apply(fact(&s, 1, 2, P, P + 6), &s, P + 6));
    assert!(owner.apply(fact(&s, 1, 4, 2 * P, 2 * P + 1), &s, 2 * P + 1));
    assert_eq!(
        owner.snapshot(2 * P + 1).unwrap().availability,
        A::Authoritative
    );
}
#[test]
fn unknown_lineage_is_sticky_even_when_the_assessment_is_older() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 1, P, P + 1), &s, P + 1));
    assert!(owner.apply(quality(&s, 1, 100, P + 2, K::Healthy, None), &s, P + 2));
    assert!(owner.apply(quality(&s, 1, 1, P + 3, K::UnknownLineage, None), &s, P + 3));
    assert!(owner.apply(fact(&s, 1, 2, 2 * P, 2 * P + 1), &s, 2 * P + 1));
    let out = owner.snapshot(2 * P + 1).unwrap();
    assert_eq!(out.availability, A::Unavailable);
    assert_eq!(out.unknown_lineage_overflows, 1);
    assert!(out.limitations.contains(L::AdmissionLoss));
    assert!(owner.apply(fact(&s, 2, 1, 2 * P, 2 * P + 2), &s, 2 * P + 2));
    assert_eq!(
        owner.snapshot(2 * P + 2).unwrap().availability,
        A::Authoritative
    );
    assert!(!owner.apply(
        quality(&s, 1, 101, 2 * P + 3, K::UnknownLineage, None),
        &s,
        2 * P + 3
    ));
}
#[test]
fn regressed_period_keeps_diagnostics_without_numerical_authority() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 1, 2 * P, 2 * P + 1), &s, 2 * P + 1));
    assert!(owner.apply(fact(&s, 1, 2, P, 2 * P + 2), &s, 2 * P + 2));
    let out = owner.snapshot(2 * P + 2).unwrap();
    assert_eq!(out.latest.unwrap().details.period_end_us, 2 * P);
    assert_eq!(out.availability, A::Unavailable);
    assert!(out.limitations.contains(L::NotComparablePeriod));
    assert!(owner.apply(fact(&s, 1, 3, 3 * P, 3 * P + 1), &s, 3 * P + 1));
    assert_eq!(
        owner.snapshot(3 * P + 1).unwrap().availability,
        A::Authoritative
    );
}
#[test]
fn invalid_origin_future_clock_and_foreign_allocation_leave_state_unchanged() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    let f = fact(&s, 1, 1, P, P + 1);
    let before = owner.snapshot(P + 1);
    assert!(!owner.apply(f, &Arc::new((*s).clone()), P + 1));
    assert!(!owner.apply(f, &s, P));
    let mut forged = f;
    forged.header.sample.source.settings_fingerprint ^= 1;
    assert!(!owner.apply(forged, &s, P + 1));
    for (family, route) in [
        (
            ObservationFamily::GlobalAccountRatio,
            SourceRoute::GlobalAccountRatio,
        ),
        (
            ObservationFamily::TopTraderAccountRatio,
            SourceRoute::TopTraderAccountRatio,
        ),
    ] {
        let mut foreign = f;
        foreign.header.family = family;
        foreign.header.sample.source.route = route;
        assert!(!owner.apply(foreign, &s, P + 1));
    }
    assert_eq!(owner.snapshot(P + 1), before);
    assert!(std::mem::size_of::<TopTraderPositionState>() <= 2048);
}
#[test]
fn disabled_family_has_no_snapshot_or_side_effect() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.top_trader_account_ratio_sampler = true;
    let off = SettingsPort::new().apply(c).unwrap();
    let mut owner = TopTraderPositionState::new(off.clone());
    assert!(owner.snapshot(P).is_none());
    assert!(!owner.apply(fact(&off, 1, 1, P, P + 1), &off, P + 1));
}

#[test]
fn source_failure_has_its_own_watermark_after_a_newer_bound_diagnostic() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 2, P, P + 1), &s, P + 1));
    assert!(owner.apply(quality(&s, 1, 98, P + 2, K::Healthy, None), &s, P + 2));
    assert!(owner.apply(quality(&s, 1, 100, P + 3, K::Timeout, Some(1)), &s, P + 3));
    assert!(owner.apply(
        quality(&s, 1, 99, P + 4, K::WorkerDisconnected, None),
        &s,
        P + 4
    ));
    assert_eq!(owner.snapshot(P + 4).unwrap().availability, A::Unavailable);
    assert_eq!(
        owner
            .snapshot(P + 4)
            .unwrap()
            .quality
            .unwrap()
            .details
            .assessment_sequence,
        100
    );
}

#[test]
fn source_recovery_and_duplicate_assessments_are_independent_of_bound_diagnostics() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(fact(&s, 1, 2, P, P + 1), &s, P + 1));
    assert!(owner.apply(
        quality(&s, 1, 98, P + 2, K::WorkerDisconnected, None),
        &s,
        P + 2
    ));
    assert!(owner.apply(quality(&s, 1, 100, P + 3, K::Timeout, Some(1)), &s, P + 3));
    let recovery = quality(&s, 1, 99, P + 4, K::Healthy, None);
    assert!(owner.apply(recovery, &s, P + 4));
    assert_eq!(
        owner.snapshot(P + 4).unwrap().availability,
        A::Authoritative
    );
    assert!(owner.apply(
        quality(&s, 1, 101, P + 5, K::WorkerDisconnected, None),
        &s,
        P + 5
    ));
    assert!(owner.apply(recovery, &s, P + 6));
    assert_eq!(owner.snapshot(P + 6).unwrap().availability, A::Unavailable);
}
