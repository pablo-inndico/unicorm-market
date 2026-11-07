use super::*;
use crate::observation_pipeline::ingress::{ObservationIngress, liquidation_item_for_test as item};
use v2_market_observation::{
    LimitationCode as L, ObservationAvailability as A, ObservationPayload, TradeSide,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn setup(enabled: bool) -> (LiquidationOwner, ObservationIngress, SharedSettingsSnapshot) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = enabled;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    (
        LiquidationOwner::new(&s, ingress.liquidation_loss()),
        ingress,
        s,
    )
}
#[test]
fn full_arc_binding_reuses_pure_amount_and_preserves_identity_across_generation() {
    let (mut owner, _, s) = setup(true);
    assert!(Arc::ptr_eq(&owner.settings, &s));
    println!(
        "liquidation_owner_shell_bytes={} rows_allocation_bytes={} pure_view_bytes={}",
        std::mem::size_of_val(&owner),
        owner.reducer.as_ref().unwrap().retained_allocation_bytes(),
        std::mem::size_of::<LiquidationWindowView>()
    );
    assert_eq!(owner.view().unwrap().retained_samples, 0);
    assert!(owner.apply(&item(&s, 1, 1_000_000), 1_000_000));
    let v = owner.view().unwrap();
    assert_eq!(v.sides[1].notional, Some(200.0));
    assert_eq!(v.availability, A::Partial);
    let foreign = Arc::new((*s).clone());
    let before = owner.view();
    assert!(!owner.apply(&item(&foreign, 999, 1_000_001), 1_000_001));
    assert_eq!(owner.view(), before);
    let mut bad = item(&s, 999, 1_000_001);
    bad.observation.header.sample.source.pair =
        v2_market_observation::PairIdentity::new("ETHUSDT").unwrap();
    assert!(!owner.apply(&bad, 1_000_001));
    assert_eq!(owner.view(), before);
    assert!(owner.apply(&item(&s, 2, 2_000_000), 2_000_000));
    assert_eq!(owner.view().unwrap().retained_samples, 1);
    assert_eq!(owner.view().unwrap().source.unwrap().source_generation, 2);
    let before = owner.view();
    assert!(owner.apply(&item(&s, 1, 2_000_001), 2_000_001));
    assert_eq!(
        owner.view(),
        before,
        "older raw work continues without entering replacement derived state"
    );
}
#[test]
fn freshness_legacy_and_queued_rows_are_explicit_and_no_owned_refresh_allocates() {
    let (mut owner, _, s) = setup(true);
    owner.apply(&item(&s, 1, 1_000_000), 1_000_000);
    owner.refresh(1_000_100);
    assert!(owner.apply(&item(&s, 1, 1_000_050), 1_000_100));
    assert_eq!(owner.view().unwrap().assessed_at_us, 1_000_100);
    assert_eq!(owner.view().unwrap().retained_samples, 2);
    let (_, allocs) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        owner.refresh(6_000_051)
    });
    assert_eq!(allocs, 0);
    assert_eq!(owner.view().unwrap().availability, A::Stale);
    let mut legacy = item(&s, 1, 6_000_052);
    legacy.observation.payload = ObservationPayload::ForcedLiquidation {
        side: TradeSide::Sell,
        price: 999.0,
        original_quantity: 7.0,
        filled_quantity: 2.0,
        partial_coverage: true,
    };
    assert!(owner.apply(&legacy, 6_000_052));
    assert!(
        owner
            .view()
            .unwrap()
            .limitations
            .contains(L::UnsupportedRoute)
    );
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    assert!(setup(false).0.view().is_none());
}
#[test]
fn loss_before_first_fact_is_quality_only_and_never_fabricates_a_span() {
    let (mut owner, ingress, s) = setup(true);
    let row = item(&s, 3, 1_000_000);
    let source = row.observation.header.sample.source;
    let loss = crate::observation_pipeline::mapper::loss_from_observation(&row.observation);
    assert!(ingress.record_scoped_liquidation_loss(loss, source, &s));
    owner.refresh(1_000_000);
    let cold = owner.view().unwrap();
    assert_eq!(cold.retained_samples, 0);
    assert_eq!(cold.covered_span_us, 0);
    assert!(cold.limitations.contains(L::AdmissionLoss));
    assert_eq!(cold.availability, A::Unavailable);
    owner.apply(&item(&s, 3, 1_000_001), 1_000_001);
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    owner.apply(&item(&s, 4, 1_000_002), 1_000_002);
    assert_eq!(owner.view().unwrap().sides[1].notional, Some(200.0));
    let before_count = owner.view().unwrap().retained_samples;
    let row = item(&s, 4, u64::MAX);
    let source = row.observation.header.sample.source;
    ingress.record_scoped_liquidation_loss(
        crate::observation_pipeline::mapper::loss_from_observation(&row.observation),
        source,
        &s,
    );
    owner.refresh(1_000_003);
    assert_eq!(owner.view().unwrap().retained_samples, before_count);
    assert_eq!(owner.view().unwrap().assessed_at_us, 1_000_003);
    assert!(
        owner
            .view()
            .unwrap()
            .limitations
            .contains(L::InvalidProviderValue)
    );
}

#[test]
fn transient_read_contention_and_opaque_producer_loss_have_distinct_recovery() {
    let (mut owner, ingress, s) = setup(true);
    owner.apply(&item(&s, 1, 1_000_000), 1_000_000);
    let tracker = owner.losses.as_ref().unwrap().clone();
    tracker.with_lock_for_test(|| owner.refresh(1_000_001));
    assert!(
        owner
            .view()
            .unwrap()
            .limitations
            .contains(L::SourceSaturated)
    );
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    owner.refresh(1_000_002);
    assert_eq!(owner.view().unwrap().sides[1].notional, Some(200.0));
    let row = item(&s, 1, 1_000_003);
    tracker.with_lock_for_test(|| {
        assert!(ingress.record_scoped_liquidation_loss(
            crate::observation_pipeline::mapper::loss_from_observation(&row.observation),
            row.observation.header.sample.source,
            &s
        ));
    });
    owner.refresh(1_000_004);
    assert!(owner.view().unwrap().limitations.contains(L::AdmissionLoss));
    assert!(
        owner
            .view()
            .unwrap()
            .limitations
            .contains(L::SourceSaturated)
    );
    owner.apply(&item(&s, 2, 1_000_005), 1_000_005);
    assert_eq!(owner.view().unwrap().sides[1].notional, Some(200.0));
}

#[test]
fn poisoned_loss_metadata_is_unavailable_rather_than_a_temporary_busy_source() {
    let (mut owner, _, s) = setup(true);
    owner.apply(&item(&s, 1, 1_000_000), 1_000_000);
    let tracker = owner.losses.as_ref().unwrap().clone();
    let failure = std::panic::catch_unwind(|| {
        tracker.with_lock_for_test(|| panic!("controlled poisoned loss metadata"))
    });
    assert!(failure.is_err());
    owner.refresh(1_000_001);
    let view = owner.view().unwrap();
    assert!(view.limitations.contains(L::SourceUnavailable));
    assert!(!view.limitations.contains(L::SourceSaturated));
    assert_eq!(view.sides[1].notional, None);
}

#[test]
fn newer_generation_loss_retires_existing_numbers_before_any_replacement_fact() {
    let (mut owner, ingress, s) = setup(true);
    owner.apply(&item(&s, 1, 1_000_000), 1_000_000);
    assert_eq!(owner.view().unwrap().sides[1].notional, Some(200.0));
    let row = item(&s, 2, 1_000_001);
    assert!(ingress.record_scoped_liquidation_loss(
        crate::observation_pipeline::mapper::loss_from_observation(&row.observation),
        row.observation.header.sample.source,
        &s
    ));
    owner.refresh(1_000_002);
    let view = owner.view().unwrap();
    assert_eq!(owner.generation, 2);
    assert_eq!(view.retained_samples, 0);
    assert_eq!(view.source, None);
    assert_eq!(view.sides[1].notional, None);
    assert!(view.limitations.contains(L::AdmissionLoss));
    assert_eq!(view.covered_span_us, 0);
    owner.apply(&item(&s, 1, 1_000_003), 1_000_003);
    assert_eq!(owner.view().unwrap(), view);
}

#[test]
fn delayed_known_loss_expires_exactly_at_window_boundary_with_fresh_surviving_input() {
    let (mut owner, ingress, s) = setup(true);
    owner.apply(&item(&s, 1, 1_000_000), 1_000_000);
    owner.apply(&item(&s, 1, 3_000_000), 3_000_000);
    assert_eq!(owner.view().unwrap().sides[1].notional, Some(400.0));
    let row = item(&s, 1, 2_000_000);
    assert!(ingress.record_scoped_liquidation_loss(
        crate::observation_pipeline::mapper::loss_from_observation(&row.observation),
        row.observation.header.sample.source,
        &s
    ));
    owner.refresh(3_000_001);
    assert_eq!(owner.view().unwrap().retained_samples, 2);
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    let boundary = 2_000_000 + s.operation_profile().policy.fast_window_us;
    owner.apply(&item(&s, 1, boundary - 1), boundary - 1);
    assert!(owner.view().unwrap().limitations.contains(L::AdmissionLoss));
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    owner.refresh(boundary);
    let view = owner.view().unwrap();
    assert!(!view.limitations.contains(L::AdmissionLoss));
    assert_eq!(view.sides[1].notional, Some(400.0));
    assert_eq!(view.retained_samples, 2);
    assert_eq!(view.availability, A::Partial);
    assert_eq!(view.last_receive_time_us, Some(boundary - 1));
}
