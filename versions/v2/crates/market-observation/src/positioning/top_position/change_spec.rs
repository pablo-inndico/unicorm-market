use super::*;
use crate::positioning::top_position::TopTraderPositionRatioDetails;
use crate::{
    DataClass, IdentityProvenance, MarketFamily, ObservationFamily, ObservationHeader,
    PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
pub(super) fn fact(
    s: &SharedSettingsSnapshot,
    generation: u64,
    request: u64,
    end: u64,
    receive: u64,
    ratio: f64,
) -> TopTraderPositionFact {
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
    TopTraderPositionFact {
        header: ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, end, receive).unwrap(),
            [],
        ),
        details: TopTraderPositionRatioDetails {
            long_short_ratio: ratio,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: receive - 1,
            request_sequence: request,
        },
    }
}
pub(super) fn apply(
    o: &mut TopTraderPositionSeries,
    f: TopTraderPositionFact,
    s: &SharedSettingsSnapshot,
) -> SeriesDisposition {
    o.apply(f, s, f.header.sample.receive_time_us)
}
pub(super) fn ready(s: &SharedSettingsSnapshot) -> TopTraderPositionSeries {
    let mut o = TopTraderPositionSeries::new(s.clone());
    apply(&mut o, fact(s, 1, 1, P, P + 1, 1.0), s);
    apply(&mut o, fact(s, 1, 2, 2 * P, 2 * P + 1, 4.0), s);
    o
}
#[test]
fn first_sample_is_missing_predecessor_and_retains_full_settings() {
    let s = settings();
    let mut o = TopTraderPositionSeries::new(s.clone());
    assert!(Arc::ptr_eq(o.settings_snapshot(), &s));
    let f = fact(&s, 1, 1, P, P + 1, 2.0);
    assert_eq!(apply(&mut o, f, &s), SeriesDisposition::First);
    let out = o.snapshot(P + 1);
    assert_eq!(out.current.unwrap().fact, f);
    assert_eq!(out.distinct_periods, 1);
    assert_eq!(out.reason, ChangeReason::MissingPredecessor);
    assert!(out.value.is_none());
}
#[test]
fn relative_domain_includes_unbounded_growth_and_complete_fall() {
    for (previous, current, expected, reason) in [
        (1.0, 4.0, Some(3.0), ChangeReason::Ready),
        (2.0, 0.0, Some(-1.0), ChangeReason::Ready),
        (2.0, 4.0, Some(1.0), ChangeReason::Ready),
        (2.0, 2.0, Some(0.0), ChangeReason::Ready),
        (0.0, 2.0, None, ChangeReason::ZeroPredecessor),
    ] {
        let s = settings();
        let mut o = TopTraderPositionSeries::new(s.clone());
        apply(&mut o, fact(&s, 1, 1, P, P + 1, previous), &s);
        assert_eq!(
            apply(&mut o, fact(&s, 1, 2, 2 * P, 2 * P + 1, current), &s),
            SeriesDisposition::Advanced
        );
        let out = o.snapshot(2 * P + 1);
        assert_eq!((out.value, out.reason), (expected, reason));
        assert_eq!(out.identity.formula, FormulaId::RatioChangeV1);
        assert_eq!(out.identity.metric, MetricId::TopTraderPositionRatioChange);
        assert_eq!(out.identity.unit, MeasurementUnit::Ratio);
        assert_eq!(out.identity.window_us, P);
    }
}
#[test]
fn confirmations_preserve_period_revision_count_and_provider_age() {
    let s = settings();
    let mut o = ready(&s);
    let f = fact(&s, 1, 3, 2 * P, 2 * P + 100, 4.0);
    assert_eq!(apply(&mut o, f, &s), SeriesDisposition::Confirmed);
    let out = o.snapshot(2 * P + 100);
    assert_eq!(out.distinct_periods, 2);
    assert_eq!(out.current.unwrap().revision, 1);
    assert_eq!(out.current.unwrap().fact, f);
    assert_eq!(out.value, Some(3.0));
    assert_eq!(out.current.unwrap().fact.details.period_end_us, 2 * P);
}
#[test]
fn every_reported_tuple_field_and_signed_zero_can_revise_a_period() {
    for field in 0..3 {
        let s = settings();
        let mut o = ready(&s);
        let mut f = fact(&s, 1, 3, 2 * P, 2 * P + 2, 4.0);
        match field {
            0 => f.details.long_short_ratio = 2.0,
            1 => f.details.long_position_fraction = 0.5,
            _ => f.details.short_position_fraction = 0.7,
        }
        assert_eq!(apply(&mut o, f, &s), SeriesDisposition::RevisedCurrent);
        let out = o.snapshot(2 * P + 2);
        assert_eq!(out.current.unwrap().revision, 2);
        assert_eq!(out.distinct_periods, 2);
        assert_eq!(out.value, Some(if field == 0 { 1.0 } else { 3.0 }));
    }
    let s = settings();
    let mut o = TopTraderPositionSeries::new(s.clone());
    apply(&mut o, fact(&s, 1, 1, P, P + 1, 0.0), &s);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 2, P, P + 2, -0.0), &s),
        SeriesDisposition::RevisedCurrent
    );
    assert_eq!(o.snapshot(P + 2).current.unwrap().revision, 2);
}
#[test]
fn retained_predecessor_revision_recomputes_only_the_new_assessment() {
    let s = settings();
    let mut o = ready(&s);
    let old = o.snapshot(2 * P + 1);
    let f = fact(&s, 1, 3, P, 2 * P + 2, 2.0);
    assert_eq!(apply(&mut o, f, &s), SeriesDisposition::RevisedPrevious);
    let new = o.snapshot(2 * P + 2);
    assert_eq!(new.previous.unwrap().revision, 2);
    assert_eq!(new.current, old.current);
    assert_eq!(new.value, Some(1.0));
    assert_eq!(old.value, Some(3.0));
    assert_eq!(new.distinct_periods, 2);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 4, P, 2 * P + 3, 2.0), &s),
        SeriesDisposition::Confirmed
    );
    assert_eq!(o.snapshot(2 * P + 3).previous.unwrap().revision, 2);
}
#[test]
fn gaps_warm_then_only_the_next_consecutive_period_can_restore_change() {
    let s = settings();
    let mut o = ready(&s);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 3, 4 * P, 4 * P + 1, 8.0), &s),
        SeriesDisposition::Gap
    );
    let out = o.snapshot(4 * P + 1);
    assert!(out.previous.is_none());
    assert_eq!((out.reason, out.value), (ChangeReason::Gap, None));
    let before = o.snapshot(4 * P + 2);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 4, 3 * P, 4 * P + 2, 2.0), &s),
        SeriesDisposition::IgnoredOlder
    );
    assert_eq!(o.snapshot(4 * P + 2), before);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 5, 5 * P, 5 * P + 1, 4.0), &s),
        SeriesDisposition::Advanced
    );
    assert_eq!(o.snapshot(5 * P + 1).value, Some(-0.5));
}
#[test]
fn replay_of_identical_causal_inputs_produces_identical_qualified_snapshots() {
    let s = settings();
    let mut a = TopTraderPositionSeries::new(s.clone());
    let mut b = TopTraderPositionSeries::new(s.clone());
    let expected: [(f64, Option<f64>, Option<f64>); 5] = [
        (1.0, None, None),
        (4.0, Some(1.0), Some(3.0)),
        (4.0, Some(2.0), Some(1.0)),
        (4.0, Some(2.0), Some(1.0)),
        (0.0, None, None),
    ];
    for ((request, end, receive, ratio), (current, previous, change)) in [
        (1, P, P + 1, 1.0),
        (2, 2 * P, 2 * P + 1, 4.0),
        (3, P, 2 * P + 2, 2.0),
        (4, 2 * P, 2 * P + 3, 4.0),
        (5, 4 * P, 4 * P + 1, 0.0),
    ]
    .into_iter()
    .zip(expected)
    {
        let f = fact(&s, 1, request, end, receive, ratio);
        assert_eq!(apply(&mut a, f, &s), apply(&mut b, f, &s));
        let x = a.snapshot(receive);
        let y = b.snapshot(receive);
        assert_eq!(x, y);
        assert_eq!(x.value.map(f64::to_bits), y.value.map(f64::to_bits));
        for snapshot in [x, y] {
            assert_eq!(
                snapshot
                    .current
                    .unwrap()
                    .fact
                    .details
                    .long_short_ratio
                    .to_bits(),
                current.to_bits()
            );
            assert_eq!(
                snapshot
                    .previous
                    .map(|v| v.fact.details.long_short_ratio.to_bits()),
                previous.map(f64::to_bits)
            );
            assert_eq!(snapshot.value.map(f64::to_bits), change.map(f64::to_bits));
        }
    }
    assert!(std::mem::size_of::<TopTraderPositionSeries>() <= 2048);
}
