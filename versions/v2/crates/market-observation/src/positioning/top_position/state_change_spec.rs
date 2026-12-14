use super::*;
use crate::positioning::top_position::{
    TOP_TRADER_POSITION_PERIOD_US as P, TopTraderPositionRatioDetails,
    change::ChangeReason,
    change_qualification::ChangeQualification as Q,
    quality::{TopTraderPositionQuality, TopTraderPositionQualityKind as K},
};
use crate::positioning::top_position::{TopTraderPositionInput, TopTraderPositionObservation};
use crate::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(in crate::positioning::top_position) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    SettingsPort::new().apply(c).unwrap()
}
pub(in crate::positioning::top_position) fn fact(
    s: &SharedSettingsSnapshot,
    generation: u64,
    seq: u64,
    end: u64,
    r: u64,
    ratio: f64,
) -> TopTraderPositionObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        generation,
        s.revision(),
        s.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, end, r).unwrap(),
            [],
        ),
        TopTraderPositionInput::Provider(TopTraderPositionRatioDetails {
            long_short_ratio: ratio,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: r - 1,
            request_sequence: seq,
        }),
    )
}
pub(in crate::positioning::top_position) fn quality(
    s: &SharedSettingsSnapshot,
    generation: u64,
    time: u64,
    kind: K,
    request: Option<u64>,
) -> TopTraderPositionObservation {
    let q = TopTraderPositionQuality {
        assessment_sequence: 1,
        assessed_at_us: time,
        kind,
        request_sequence: request,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: u64::from(kind == K::UnknownLineage),
        sampler_reason: None,
        telemetry: None,
    };
    assert!(q.is_valid());
    let mut h = fact(s, generation, 1, time, time, 1.0).header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.limitations = q.limitations();
    Observation::new(h, TopTraderPositionInput::Quality(q))
}
pub(in crate::positioning::top_position) fn ready(
    s: &SharedSettingsSnapshot,
) -> TopTraderPositionState {
    let mut o = TopTraderPositionState::new(s.clone());
    assert!(o.apply(fact(s, 1, 1, P, P + 1, 1.0), s, P + 1));
    assert!(o.apply(fact(s, 1, 2, 2 * P, 2 * P + 1, 4.0), s, 2 * P + 1));
    o
}
#[test]
fn retained_previous_revision_preserves_current_fact_and_source_authority() {
    let s = settings();
    let mut o = ready(&s);
    let before = o.snapshot(2 * P + 1).unwrap();
    assert!(o.apply(fact(&s, 1, 3, P, 2 * P + 2, 2.0), &s, 2 * P + 2));
    let raw = o.snapshot(2 * P + 2).unwrap();
    assert_eq!(raw.latest, before.latest);
    assert_eq!(raw.availability, A::Authoritative);
    assert_eq!(raw.distinct_periods, 2);
    let changed = o.change_snapshot(2 * P + 2).unwrap();
    assert_eq!(changed.series.value, Some(1.0));
    assert_eq!(changed.series.previous.unwrap().revision, 2);
    assert_eq!(changed.series.current.unwrap().revision, 1);
}
#[test]
fn actual_owner_publishes_same_authority_and_asof_without_recomputing_inputs() {
    let s = settings();
    let o = ready(&s);
    let raw = o.snapshot(2 * P + 1).unwrap();
    let change = o.change_snapshot(2 * P + 1).unwrap();
    assert_eq!(change.series.value, Some(3.0));
    assert_eq!(change.availability, A::Authoritative);
    assert_eq!(change.series.assessed_at_us, raw.assessed_at_us);
    assert_eq!(change.series.settings_fingerprint, s.fingerprint());
    assert_eq!(change.series.current.unwrap().fact, raw.latest.unwrap());
    assert!(Arc::ptr_eq(o.settings_snapshot(), &s));
    assert!(std::mem::size_of::<TopTraderPositionState>() <= 2048);
}
#[test]
fn request_scoped_quality_not_latest_quality_kind_owns_change_authority() {
    let s = settings();
    let mut o = ready(&s);
    assert!(o.apply(
        quality(&s, 1, 2 * P + 2, K::Timeout, Some(1)),
        &s,
        2 * P + 2
    ));
    assert_eq!(
        o.change_snapshot(2 * P + 2).unwrap().series.value,
        Some(3.0)
    );
    assert!(o.apply(
        quality(&s, 1, 2 * P + 3, K::Timeout, Some(3)),
        &s,
        2 * P + 3
    ));
    let out = o.change_snapshot(2 * P + 3).unwrap();
    assert_eq!(
        (out.series.value, out.availability, out.reason),
        (None, A::Unavailable, Q::SourceUnavailable)
    );
    assert!(o.snapshot(2 * P + 3).unwrap().latest.is_some());
}
#[test]
fn previous_period_expiry_removes_change_while_current_provider_fact_is_fresh() {
    let s = settings();
    let o = ready(&s);
    let now = P
        + s.candidate()
            .observation_policy
            .top_trader_position_ratio_stale_after_us
        + 1;
    assert_eq!(o.snapshot(now).unwrap().availability, A::Authoritative);
    let change = o.change_snapshot(now).unwrap();
    assert_eq!(
        (change.series.value, change.availability, change.reason),
        (None, A::Stale, Q::Numerical(ChangeReason::Stale))
    );
}
#[test]
fn new_generation_quality_resets_both_states_and_then_requires_two_new_periods() {
    let s = settings();
    let mut o = ready(&s);
    assert!(o.apply(quality(&s, 2, 2 * P + 2, K::Starting, None), &s, 2 * P + 2));
    let warm = o.change_snapshot(2 * P + 2).unwrap();
    assert!(warm.series.current.is_none());
    assert_eq!(warm.series.source_generation, 2);
    assert!(warm.series.value.is_none());
    assert!(o.apply(fact(&s, 2, 1, 2 * P, 2 * P + 3, 4.0), &s, 2 * P + 3));
    assert!(o.change_snapshot(2 * P + 3).unwrap().series.value.is_none());
    assert!(o.apply(fact(&s, 2, 2, 3 * P, 3 * P + 1, 2.0), &s, 3 * P + 1));
    assert_eq!(
        o.change_snapshot(3 * P + 1).unwrap().reason,
        Q::SourceUnavailable
    );
    let mut healthy = quality(&s, 2, 3 * P + 2, K::Starting, None);
    let TopTraderPositionInput::Quality(mut status) = healthy.payload else {
        unreachable!()
    };
    status.kind = K::Healthy;
    status.assessment_sequence = 2;
    status.telemetry = Some(
        crate::positioning::top_position::quality::TopTraderPositionSamplerTelemetry {
            last_request_sequence: 2,
            requests: 2,
            rate_limits: 0,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        },
    );
    healthy.header.limitations = status.limitations();
    healthy.payload = TopTraderPositionInput::Quality(status);
    assert!(status.matches_header(&healthy.header));
    assert!(o.apply(healthy, &s, 3 * P + 2));
    assert_eq!(
        o.change_snapshot(3 * P + 2).unwrap().series.value,
        Some(-0.5)
    );
}
#[test]
fn invalid_foreign_full_allocation_cannot_advance_series_behind_raw_state() {
    let s = settings();
    let mut o = ready(&s);
    let before = o.change_snapshot(2 * P + 2);
    assert!(!o.apply(
        fact(&s, 1, 3, 2 * P, 2 * P + 2, 8.0),
        &Arc::new((*s).clone()),
        2 * P + 2
    ));
    assert_eq!(o.change_snapshot(2 * P + 2), before);
}
#[test]
fn application_ordinal_preserves_actual_order_when_all_clocks_are_equal() {
    let s = settings();
    let mut o = TopTraderPositionState::new(s.clone());
    let t = 2 * P + 1;
    assert_eq!(o.change_snapshot(t).unwrap().application_ordinal, Some(0));
    for (i, input) in [
        quality(&s, 1, t, K::Starting, None),
        fact(&s, 1, 1, P, t, 1.0),
        fact(&s, 1, 2, 2 * P, t, 4.0),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(o.apply(input, &s, t));
        assert_eq!(
            o.change_snapshot(t).unwrap().application_ordinal,
            Some(i as u64 + 1)
        );
    }
}
#[test]
fn exhausted_application_counter_preserves_data_until_valid_generation_reset() {
    let s = settings();
    let mut o = ready(&s);
    o.applications = Some(u64::MAX);
    let before = o.snapshot(3 * P + 1).unwrap().latest;
    assert!(o.apply(fact(&s, 1, 3, 3 * P, 3 * P + 1, 8.0), &s, 3 * P + 1));
    let out = o.change_snapshot(3 * P + 1).unwrap();
    assert_eq!(out.application_ordinal, None);
    assert_eq!(out.series.value, None);
    assert!(out.limitations.contains(L::ArithmeticOverflow));
    assert_eq!(o.snapshot(3 * P + 1).unwrap().latest, before);
    let mut invalid = fact(&s, 2, 1, 3 * P, 3 * P + 2, 2.0);
    let TopTraderPositionInput::Provider(ref mut d) = invalid.payload else {
        unreachable!()
    };
    d.long_position_fraction = 2.0;
    assert!(!o.apply(invalid, &s, 3 * P + 2));
    assert_eq!(
        o.change_snapshot(3 * P + 2).unwrap().application_ordinal,
        None
    );
    assert!(o.apply(fact(&s, 2, 1, 3 * P, 3 * P + 3, 2.0), &s, 3 * P + 3));
    assert_eq!(
        o.change_snapshot(3 * P + 3).unwrap().application_ordinal,
        Some(1)
    );
}
