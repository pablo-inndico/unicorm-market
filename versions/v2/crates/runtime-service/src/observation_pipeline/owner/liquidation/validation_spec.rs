use super::*;
use v2_market_observation::{
    LimitationCode as L, ObservationAvailability as A, ObservationFamily as F,
};

#[test]
fn actual_128_item_burst_full_loss_is_scoped_and_the_trade_peer_still_progresses() {
    let mut f = Fixture::new(settings());
    let baseline = f.publish();
    assert_eq!(baseline.families[3].telemetry.queue_capacity, 128);
    for _ in 0..128 {
        let event = f.envelope(AggressorSide::Sell, 98.5);
        assert_eq!(f.admit(&event), IngressOutcome::Accepted);
    }
    let extra = f.envelope(AggressorSide::Buy, 98.5);
    assert_eq!(f.admit(&extra), IngressOutcome::Full);
    let queues = f.state().ingress.snapshot();
    let q = queues.family(F::ForcedLiquidation).unwrap();
    assert_eq!(
        (q.capacity, q.depth, q.high_water, q.drops),
        (128, 128, 128, 1)
    );
    assert_eq!(queues.family(F::ExecutedTrade).unwrap().drops, 0);
    f.peer();
    // The real round-robin receiver must service the queued peer within a turn.
    for _ in 0..2 {
        f.consume();
    }
    assert_eq!(f.state().families[0].observed, 1);
    for _ in 0..127 {
        f.consume();
    }
    let published = f.publish();
    let family = &published.families[3];
    assert_eq!((family.observed, family.lost), (128, 1));
    assert_eq!(family.last_sequence, 0);
    assert_eq!(family.telemetry.queue_depth, 0);
    assert_eq!(family.telemetry.fair_service_turns, 128);
    assert_eq!(published.families[0].observed, 1);
    assert_eq!(published.families[0].lost, 0);
    // The frozen legacy trade bridge declares missing payload identity even
    // without loss. Liquidation saturation cannot add a peer limitation.
    assert_eq!(published.families[0].availability, A::Partial);
    assert_eq!(
        &*published.families[0].limitations,
        &[L::PayloadIdentityMissing]
    );
    let liq = published.liquidation.unwrap();
    assert_eq!(liq.window.retained_samples, 128);
    assert!(liq.window.limitations.contains(L::AdmissionLoss));
    assert!(liq.window.limitations.contains(L::PartialProviderCoverage));
    assert!(
        liq.window
            .sides
            .iter()
            .all(|s| s.notional.is_none() && s.intensity.is_none())
    );
    assert_eq!(liq.window.availability, A::Unavailable);
    assert_eq!(liq.settings_revision, f.settings.revision());
    assert_eq!(liq.settings_fingerprint, f.settings.fingerprint());
    assert!(f.state_mut().receiver.try_next().is_none());
    f.close();
}

#[test]
fn malformed_adapter_companion_is_one_loss_and_never_a_rich_sample_or_peer_loss() {
    let mut f = Fixture::new(settings());
    let good = f.envelope(AggressorSide::Buy, 98.5);
    assert_eq!(f.admit(&good), IngressOutcome::Accepted);
    f.consume();
    let valid = f.publish();
    assert_eq!(
        valid.liquidation.unwrap().window.sides[0].notional,
        Some(98.5)
    );
    let mut bad = f.envelope(AggressorSide::Sell, 98.5);
    let Some(LiquidationCompanionDisposition::Available(value)) = bad.liquidation else {
        unreachable!()
    };
    bad.liquidation = Some(LiquidationCompanionDisposition::Rejected(
        LiquidationRejectionBoundary {
            route: v2_market_data_binance::FuturesStreamRoute::Market,
            reason: LiquidationRejection::InvalidPrice,
            symbol: Some(value.symbol),
            pair: Some(value.pair),
            market_family: value.market_family,
            source_generation: value.source_generation,
            source_revision: value.source_revision,
            source_fingerprint: value.source_fingerprint,
            event_time_us: value.event_time_us,
            receive_time_us: value.receive_time_us,
        },
    ));
    assert!(matches!(
        bad.liquidation,
        Some(v2_market_data_binance::liquidation::LiquidationCompanionDisposition::Rejected(_))
    ));
    let before = f.runtime.canonical_revision();
    assert_eq!(f.admit(&bad), IngressOutcome::Unavailable);
    assert_eq!(f.runtime.canonical_revision(), before + 1);
    assert!(f.state_mut().receiver.try_next().is_none());
    f.peer();
    f.consume();
    f.state_mut().refresh_unit(crate::now_us(), &mut |_| {});
    let published = f.publish();
    assert_eq!(
        (published.families[3].observed, published.families[3].lost),
        (1, 1)
    );
    assert_eq!(
        (published.families[0].observed, published.families[0].lost),
        (1, 0)
    );
    let liq = published.liquidation.unwrap();
    assert_eq!(liq.latest, valid.liquidation.unwrap().latest);
    assert_eq!(liq.window.retained_samples, 1);
    assert!(liq.window.limitations.contains(L::AdmissionLoss));
    assert!(liq.window.sides.iter().all(|s| s.notional.is_none()));
    f.close();
}

#[test]
fn passive_cache_contention_delays_publication_without_delaying_owner_processing() {
    let mut f = Fixture::new(settings());
    let first = f.envelope(AggressorSide::Sell, 98.5);
    assert_eq!(f.admit(&first), IngressOutcome::Accepted);
    f.consume();
    let baseline = f.publish();
    let cache = f.state().cache.clone();
    let expected = cache.with_read_lock_for_test(|| {
        let next = f.envelope(AggressorSide::Buy, 98.5);
        assert_eq!(f.admit(&next), IngressOutcome::Accepted);
        f.consume();
        assert_eq!(f.state().families[3].observed, 2);
        let assessed = f.state().liquidation.snapshot().unwrap();
        f.state_mut().publish();
        assert!(
            f.state().dirty,
            "busy observer must leave a publication retry"
        );
        assert!(Arc::ptr_eq(&cache.try_snapshot().unwrap(), &baseline));
        assessed
    });
    let published = f.publish();
    assert_eq!(published.liquidation, Some(expected));
    assert_eq!(published.families[3].observed, 2);
    assert_eq!(published.families[3].telemetry.fair_service_turns, 2);
    assert!(f.state_mut().receiver.try_next().is_none());
    f.close();
}

#[test]
fn cold_restart_warms_only_new_inputs_and_does_not_mutate_an_unused_archive() {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    struct Archive(std::path::PathBuf);
    impl Drop for Archive {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let archive = Archive(std::env::temp_dir().join(format!(
        "v2-liquidation-unused-archive-{}-{}-{}",
        std::process::id(),
        crate::now_us(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    std::fs::create_dir(&archive.0).unwrap();
    let sentinel = archive.0.join("previous-session.bin");
    std::fs::write(&sentinel, b"old session must never seed online state").unwrap();
    let s = settings();
    let mut old = Fixture::new(s.clone());
    let input = old.envelope(AggressorSide::Sell, 98.5);
    assert_eq!(old.admit(&input), IngressOutcome::Accepted);
    old.consume();
    assert_eq!(
        old.publish().liquidation.unwrap().window.retained_samples,
        1
    );
    old.close();
    let mut fresh = Fixture::new(s.clone());
    let cold = fresh.publish();
    let liq = cold.liquidation.unwrap();
    assert_eq!((liq.owner_generation, liq.window.retained_samples), (0, 0));
    assert_eq!(liq.window.availability, A::Warming);
    assert_eq!(liq.window.source, None);
    assert_eq!(liq.latest, None);
    assert_eq!(cold.families[3].observed, 0);
    assert_eq!(
        (cold.settings_revision, cold.settings_fingerprint),
        (s.revision(), s.fingerprint())
    );
    let next = fresh.envelope(AggressorSide::Buy, 98.5);
    assert_eq!(fresh.admit(&next), IngressOutcome::Accepted);
    fresh.consume();
    let live = fresh.publish();
    let view = live.liquidation.unwrap().window;
    assert_eq!((live.families[3].observed, view.retained_samples), (1, 1));
    assert_eq!(view.sides[0].notional, Some(98.5));
    assert_eq!(view.sides[1].samples, 0);
    assert_eq!(
        std::fs::read(&sentinel).unwrap(),
        b"old session must never seed online state"
    );
    assert_eq!(std::fs::read_dir(&archive.0).unwrap().count(), 1);
    fresh.close();
}

#[test]
fn assertion_unwind_releases_owner_and_idle_history_through_existing_cleanup() {
    let mut f = Fixture::new(settings());
    let history = Arc::downgrade(f.history.as_ref().unwrap());
    let cleanup = f.cleanup_complete.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let input = f.envelope(AggressorSide::Sell, 98.5);
        assert_eq!(f.admit(&input), IngressOutcome::Accepted);
        f.consume();
        panic!("controlled liquidation validation assertion unwind");
    }));
    let payload = result.expect_err("controlled assertion must unwind");
    assert_eq!(
        payload.downcast_ref::<&str>(),
        Some(&"controlled liquidation validation assertion unwind"),
        "an earlier unexpected panic cannot satisfy this proof"
    );
    assert!(
        cleanup.load(Ordering::Acquire),
        "owner shutdown, successful child result and idle history Drop must all complete"
    );
    assert!(
        history.upgrade().is_none(),
        "idle history ownership survived fixture unwind"
    );
}
