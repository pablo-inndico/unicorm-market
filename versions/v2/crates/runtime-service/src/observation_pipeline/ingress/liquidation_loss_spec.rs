use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress},
    mapper::monotonic_now_us,
    open_interest_audit::CaptureBinding,
};
use v2_market_observation::{liquidation::*, *};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
impl LiquidationLossTracker {
    pub(crate) fn with_existing_poison_for_test(&self, operation: impl FnOnce()) {
        let _held = self
            .latest
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        operation();
    }
}

pub(crate) fn settings(enabled: bool, capacity: usize) -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = enabled;
    c.observation_policy.liquidation_queue_capacity = capacity;
    SettingsPort::new().apply(c).unwrap()
}
pub(crate) fn item(
    s: &SharedSettingsSnapshot,
    generation: u64,
    received: u64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::PayloadVerified,
        generation,
        s.revision(),
        s.fingerprint(),
    );
    ObservationWorkItem {
        point: Default::default(),
        settings: s.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ForcedLiquidation,
                ProviderSampleIdentity::new(source, 0, received, received).unwrap(),
                [LimitationCode::PartialProviderCoverage],
            ),
            ObservationPayload::ForcedLiquidationDetails(LiquidationDetails {
                instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
                side: LiquidationOrderSide::Sell,
                status: LiquidationOrderStatus::Filled,
                quantity_unit: LiquidationQuantityUnit::BaseAsset,
                order_price: 999.0,
                average_price: 100.0,
                original_quantity: 7.0,
                last_filled_quantity: 1.0,
                filled_quantity: 2.0,
                trade_time_us: received - 1,
            }),
        ),
    }
}
fn loss(generation: u64, received: u64) -> ObservationIngressLoss {
    ObservationIngressLoss {
        family: ObservationFamily::ForcedLiquidation,
        source_generation: generation,
        provider_sequence: 0,
        event_time_us: received,
        receive_time_us: received,
    }
}
#[test]
fn scoped_refusal_retains_exact_origin_and_generic_foreign_fallback_cannot_poison() {
    let s = settings(true, 1);
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    let tracker = ingress.liquidation_loss().unwrap();
    let source = item(&s, 1, 100).observation.header.sample.source;
    let before = tracker.snapshot().unwrap();
    let before_ingress = ingress.snapshot();
    let foreign = Arc::new((*s).clone());
    assert!(!ingress.record_scoped_liquidation_loss(
        loss(999, 100),
        SourceIdentity {
            source_generation: 999,
            ..source
        },
        &foreign
    ));
    let wrong_pair = SourceIdentity {
        pair: PairIdentity::new("ETHUSDT").unwrap(),
        ..source
    };
    assert!(!ingress.record_scoped_liquidation_loss(loss(1, 100), wrong_pair, &s));
    assert_eq!(tracker.snapshot().unwrap(), before);
    assert_eq!(
        ingress.snapshot(),
        before_ingress,
        "foreign origin cannot mutate raw counters or generation"
    );
    let count = ingress.snapshot();
    ingress.record_loss(loss(999, 100));
    assert_eq!(tracker.snapshot().unwrap(), before);
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        1
    );
    assert_eq!(
        count
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        0
    );
    // A fresh ingress prevents generic generation999 from rejecting legitimate generation1.
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    assert!(ingress.record_scoped_liquidation_loss(loss(1, 100), source, &s));
    assert_eq!(
        ingress
            .liquidation_loss()
            .unwrap()
            .snapshot()
            .unwrap()
            .receive_time_us,
        100
    );
}
#[test]
fn full_and_disconnected_are_seen_without_recording_or_draining_old_loss_queues() {
    let s = settings(true, 1);
    let (ingress, receiver) = ObservationIngress::bounded(s.clone());
    assert_eq!(
        ingress.try_publish(item(&s, 1, 100)),
        IngressOutcome::Accepted
    );
    let (outcome, allocs) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            ingress.try_publish(item(&s, 1, 101))
        });
    assert_eq!(outcome, IngressOutcome::Full);
    assert_eq!(allocs, 0);
    assert_eq!(
        ingress
            .liquidation_loss()
            .unwrap()
            .snapshot()
            .unwrap()
            .receive_time_us,
        101
    );
    drop(receiver);
    assert_eq!(
        ingress.try_publish(item(&s, 1, 102)),
        IngressOutcome::Disconnected
    );
    let tracker = ingress.liquidation_loss().unwrap();
    assert_eq!(tracker.snapshot().unwrap().receive_time_us, 102);
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        2
    );
    assert!(
        ingress.take_bound_losses().items.is_empty(),
        "unbound loss ownership is unchanged"
    );
}
#[test]
fn bounded_tracker_handles_delayed_older_unknown_and_contended_losses() {
    let s = settings(true, 1);
    let tracker = LiquidationLossTracker::new(s);
    tracker.observe(loss(2, 200));
    tracker.observe(loss(1, 999));
    tracker.observe(loss(2, 150));
    assert_eq!(
        tracker.snapshot().unwrap(),
        LiquidationLossSnapshot {
            generation: 2,
            receive_time_us: 200,
            opaque_generation: 0
        }
    );
    let guard = tracker.latest.lock().unwrap();
    let (_, allocs) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        tracker.observe(loss(2, 300))
    });
    assert_eq!(allocs, 0);
    assert!(tracker.snapshot().is_err());
    drop(guard);
    assert_eq!(tracker.snapshot().unwrap().opaque_generation, 2);
    tracker.observe(loss(3, 0));
    assert_eq!(tracker.snapshot().unwrap().opaque_generation, 3);
    tracker.observe(loss(4, 400));
    assert_eq!(tracker.snapshot().unwrap().generation, 4);
}
#[test]
fn poisoned_tracker_is_explicitly_unreadable_and_disabled_ingress_has_no_tracker() {
    let tracker = LiquidationLossTracker::new(settings(true, 1));
    let _ = std::panic::catch_unwind(|| {
        let _guard = tracker.latest.lock().unwrap();
        panic!("controlled source loss poison");
    });
    tracker.observe(loss(2, 200));
    assert!(tracker.snapshot().is_err());
    let (disabled, _) = ObservationIngress::bounded(settings(false, 1));
    assert!(disabled.liquidation_loss().is_none());
    println!(
        "loss_tracker_bytes={} telemetry_bytes={}",
        std::mem::size_of::<LiquidationLossTracker>(),
        std::mem::size_of::<super::super::FamilyTelemetry>()
    );
}
