use super::*;
use crate::observation_pipeline::ingress::{ObservationIngress, liquidation_item_for_test as item};
use v2_market_observation::{LimitationCode as L, ObservationAvailability as A};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn setup(enabled: bool) -> (LiquidationOwner, ObservationIngress, SharedSettingsSnapshot) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = enabled;
    c.observation_policy.companion_recording_enabled = false;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    (
        LiquidationOwner::new(&s, ingress.liquidation_loss()),
        ingress,
        s,
    )
}

#[test]
fn disabled_has_no_section_and_cold_enabled_is_partial_warming_without_numbers() {
    assert!(setup(false).0.snapshot().is_none());
    let (owner, _, settings) = setup(true);
    let snapshot = owner.snapshot().unwrap();
    assert!(snapshot.is_valid());
    assert_eq!(snapshot.settings_revision, settings.revision());
    assert_eq!(snapshot.settings_fingerprint, settings.fingerprint());
    assert_eq!(snapshot.window, owner.view().unwrap());
    assert_eq!(snapshot.window.availability, A::Warming);
    assert!(snapshot.latest.is_none());
    assert!(
        snapshot
            .window
            .limitations
            .contains(L::PartialProviderCoverage)
    );
}

#[test]
fn snapshot_copies_exact_cached_output_without_a_quality_read_or_allocation() {
    let (mut owner, _, settings) = setup(true);
    let input = item(&settings, 1, 1_000_000);
    assert!(owner.apply(&input, 1_000_000));
    let expected = owner.snapshot().unwrap();
    assert!(expected.is_valid());
    assert_eq!(expected.window, owner.view().unwrap());
    let latest = expected.latest.unwrap();
    assert_eq!(latest.sample, input.observation.header.sample);
    assert_eq!(latest.limitations, input.observation.header.limitations);
    assert!(Arc::ptr_eq(&owner.settings, &settings));
    owner.losses.as_ref().unwrap().with_lock_for_test(|| {
        assert_eq!(
            owner.snapshot(),
            Some(expected),
            "snapshot must not read busy quality"
        );
    });
    let (_, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            assert_eq!(owner.snapshot(), Some(expected));
        });
    assert_eq!(allocations, 0);
    println!(
        "liquidation_public_snapshot_bytes={} owner_bytes={} rows_bytes={}",
        std::mem::size_of_val(&expected),
        std::mem::size_of_val(&owner),
        owner.reducer.as_ref().unwrap().retained_allocation_bytes()
    );
}

#[test]
fn arithmetic_rejected_input_is_retained_against_input_not_contribution_watermark() {
    let (mut owner, _, settings) = setup(true);
    let mut input = item(&settings, 1, 1_000_000);
    let ObservationPayload::ForcedLiquidationDetails(ref mut fact) = input.observation.payload
    else {
        panic!()
    };
    fact.average_price = f64::MAX;
    assert!(owner.apply(&input, 1_000_000));
    let snapshot = owner.snapshot().unwrap();
    assert!(snapshot.is_valid());
    assert_eq!(
        snapshot.latest.unwrap().sample,
        input.observation.header.sample
    );
    assert_eq!(snapshot.window.last_input_receive_time_us, Some(1_000_000));
    assert_eq!(snapshot.window.last_receive_time_us, None);
    assert_eq!(snapshot.window.retained_samples, 0);
    assert_eq!(snapshot.window.availability, A::Unavailable);
}

#[test]
fn legacy_and_expiry_preserve_last_enriched_input_but_new_generation_loss_hides_it() {
    let (mut owner, ingress, settings) = setup(true);
    assert!(owner.apply(&item(&settings, 1, 1_000_000), 1_000_000));
    let latest = owner.snapshot().unwrap().latest;
    let mut legacy = item(&settings, 1, 1_000_001);
    legacy.observation.payload = ObservationPayload::ForcedLiquidation {
        side: v2_market_observation::TradeSide::Sell,
        price: 100.0,
        original_quantity: 1.0,
        filled_quantity: 1.0,
        partial_coverage: true,
    };
    assert!(owner.apply(&legacy, 1_000_001));
    assert_eq!(owner.snapshot().unwrap().latest, latest);
    let later = 1_000_001 + settings.operation_profile().policy.fast_window_us;
    owner.refresh(later);
    let stale = owner.snapshot().unwrap();
    assert!(stale.is_valid());
    assert_eq!(stale.latest, latest);
    assert_eq!(stale.window.retained_samples, 0);
    let replacement = item(&settings, 2, later + 1);
    assert!(ingress.record_scoped_liquidation_loss(
        crate::observation_pipeline::mapper::loss_from_observation(&replacement.observation),
        replacement.observation.header.sample.source,
        &settings
    ));
    owner.refresh(later + 1);
    let retired = owner.snapshot().unwrap();
    assert_eq!(retired.owner_generation, 2);
    assert!(retired.latest.is_none());
    assert!(retired.is_valid());
}

#[test]
fn future_foreign_retired_and_expired_inputs_cannot_replace_last_enriched_input() {
    let (mut owner, _, settings) = setup(true);
    assert!(owner.apply(&item(&settings, 2, 1_000_000), 1_000_000));
    let expected = owner.snapshot().unwrap().latest;
    assert!(owner.apply(&item(&settings, 1, 1_000_001), 1_000_001));
    assert_eq!(owner.snapshot().unwrap().latest, expected);
    let foreign = Arc::new((*settings).clone());
    assert!(!owner.apply(&item(&foreign, 3, 1_000_002), 1_000_002));
    assert_eq!(owner.snapshot().unwrap().latest, expected);
    assert!(!owner.apply(&item(&settings, 2, 1_000_003), 1_000_002));
    assert_eq!(owner.snapshot().unwrap().latest, expected);
    owner.refresh(1_000_001 + settings.operation_profile().policy.fast_window_us);
    assert!(owner.apply(&item(&settings, 2, 1_000_001), 1_000_001));
    assert_eq!(owner.snapshot().unwrap().latest, expected);
}
