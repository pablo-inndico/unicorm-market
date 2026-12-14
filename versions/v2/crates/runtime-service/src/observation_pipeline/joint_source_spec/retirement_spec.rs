//! Remaining shared physical-route interactions use the original actual handoffs.
use super::fixture;
use crate::observation_pipeline::{
    ingress::{IngressOutcome as O, ObservationIngress, point_currency::PointRole},
    mark_transport,
    point_time_spec::fixture as points,
};
use v2_market_observation::{
    LimitationCode as L, MarketFamily, ObservationFamily as F, PointCurrencyState as C,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn liquidation_retires_old_market_inputs_then_new_mark_retires_liquidation_metrics_only() {
    let f = fixture::runtime();
    let time = fixture::time();
    fixture::mark(&f, 7, time);
    f.send(fixture::trade(&f.settings, 7, 1, time + 1_000));
    let held = fixture::wait_trade(&f, 7, 1);
    f.send(fixture::liquidation(&f.settings, 8, time + 2_000));
    let current = fixture::wait(&f, |s| {
        s.liquidation.is_some_and(|l| {
            l.latest
                .is_some_and(|v| v.sample.source.source_generation == 8)
        })
    });
    let raw = current.liquidation.unwrap().latest;
    assert!(
        current
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    assert!(current.metrics.iter().all(|m| m.value.is_none()));
    assert_eq!(
        current.point_currency.as_ref().unwrap().mark.state,
        C::EpochChanged
    );
    assert_eq!(
        current.public_trades.as_ref().unwrap().inputs[0].fact,
        held.public_trades.as_ref().unwrap().inputs[0].fact
    );
    assert!(
        current
            .liquidation
            .unwrap()
            .window
            .sides
            .iter()
            .any(|s| s.notional.is_some())
    );
    let newer = fixture::mark(&f, 9, time + 3_000);
    let retired = newer.liquidation.unwrap();
    assert_eq!(retired.latest, raw);
    assert_eq!(
        retired.window.retained_samples,
        current.liquidation.unwrap().window.retained_samples
    );
    assert!(
        retired
            .window
            .sides
            .iter()
            .all(|s| s.notional.is_none() && s.intensity.is_none())
    );
    assert!(retired.window.limitations.contains(L::SourceUnavailable));
    assert!(
        newer
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
}

#[test]
fn disabled_mark_role_observes_transport_without_admitting_a_mark_or_certifying_cached_trade() {
    let f = fixture::runtime_with_roles(true, false, true);
    let time = fixture::time();
    f.send(fixture::trade(&f.settings, 7, 1, time));
    let held = fixture::wait_trade(&f, 7, 1);
    assert!(held.metrics.iter().any(|m| m.value.is_some()));
    f.send(points::mark_at(
        &f.settings,
        Some(time + 1_000),
        8,
        true,
        101,
        time + 1_000,
    ));
    let s = fixture::wait(&f, |s| {
        s.market_transport
            .as_ref()
            .is_some_and(|v| v.usd_m.known_epoch == Some(8))
    });
    assert!(s.reference.is_none_or(|r| r.mark.is_none()));
    assert!(s.metrics.iter().all(|m| m.value.is_none()));
    assert_eq!(
        s.public_trades.as_ref().unwrap().inputs[0].quality.currency,
        C::EpochChanged
    );
    assert!(
        s.families
            .iter()
            .all(|r| r.family != F::ReferencePrice || r.observed == 0)
    );
}

#[test]
fn disabled_liquidation_role_observes_transport_without_publishing_liquidation_data() {
    let f = fixture::runtime_with_roles(true, true, false);
    let time = fixture::time();
    assert!(
        fixture::mark(&f, 7, time)
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    f.send(fixture::liquidation(&f.settings, 8, time + 1_000));
    let s = fixture::wait(&f, |s| {
        s.market_transport
            .as_ref()
            .is_some_and(|v| v.usd_m.known_epoch == Some(8))
    });
    assert!(s.liquidation.is_none_or(|v| v.latest.is_none()));
    assert!(
        s.reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    assert_eq!(
        s.point_currency.as_ref().unwrap().mark.state,
        C::EpochChanged
    );
    assert!(
        s.families
            .iter()
            .all(|r| r.family != F::ForcedLiquidation || r.observed == 0)
    );
}

#[test]
fn failed_mark_enqueue_observes_new_transport_without_certifying_or_relabelling_queued_data() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.reference_price_bridge = true;
    c.observation_policy.reference_queue_capacity = 1;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
    let time = fixture::time();
    for (epoch, offset, outcome) in [(7, 0, O::Accepted), (8, 1_000, O::Full)] {
        let parsed = points::mark_at(&s, Some(time + offset), epoch, true, 101, time + offset);
        assert_eq!(
            mark_transport::admit_to_timed(
                &ingress,
                &parsed.event,
                parsed.mark.unwrap(),
                parsed.source_time,
                &s
            ),
            outcome
        );
    }
    let read = ingress.snapshot();
    assert_eq!(read.market.unwrap().known(MarketFamily::UsdM), Some(8));
    let role = read
        .point_currency
        .as_ref()
        .unwrap()
        .role(PointRole::Mark)
        .unwrap();
    assert_eq!(role.known_epoch, 8);
    assert_eq!(
        role.admitted_epoch, 7,
        "failed replacement cannot acquire data authority"
    );
    assert_eq!(read.family(F::ReferencePrice).unwrap().drops, 1);
    assert_eq!(
        receiver
            .try_next()
            .unwrap()
            .observation
            .header
            .sample
            .source
            .source_generation,
        7
    );
    assert!(receiver.try_next().is_none());
}
