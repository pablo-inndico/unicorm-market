use super::*;
use crate::observation_pipeline::ingress::{
    ObservationIngress, ObservationIngressLoss, liquidation_item_for_test as item,
};
use std::sync::Arc;
use v2_market_dataset::LiquidationQualityRead;
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
fn setup() -> (LiquidationOwner, ObservationIngress, SharedSettingsSnapshot) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = true;
    c.observation_policy.companion_recording_enabled = false;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    (
        LiquidationOwner::new(&s, ingress.liquidation_loss()),
        ingress,
        s,
    )
}
fn loss(ingress: &ObservationIngress, s: &SharedSettingsSnapshot, generation: u64, received: u64) {
    let source = item(s, generation, received)
        .observation
        .header
        .sample
        .source;
    assert!(ingress.record_scoped_liquidation_loss(
        ObservationIngressLoss {
            family: ObservationFamily::ForcedLiquidation,
            source_generation: generation,
            provider_sequence: 0,
            event_time_us: received,
            receive_time_us: received
        },
        source,
        s
    ));
}
#[test]
fn actual_owner_captures_pre_input_clock_and_shared_settings_without_recording_allocations() {
    let (mut owner, _, s) = setup();
    let first = item(&s, 1, 1000);
    println!(
        "liquidation_emission_bytes={} owner_shell_bytes={}",
        std::mem::size_of::<EmissionState>(),
        std::mem::size_of_val(&owner)
    );
    let (_, allocs) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        assert!(owner.apply_and_record(&first, 1001, None));
    });
    assert_eq!(allocs, 0);
    assert!(Arc::ptr_eq(&owner.settings, &s));
    let ctx = owner.emission.current.unwrap();
    assert_eq!(ctx.pre_input_assessed_at_us, 0);
    assert_eq!(ctx.refresh_at_us, 1001);
    assert_eq!(ctx.quality.read, LiquidationQualityRead::Healthy);
    assert_eq!(ctx.result.sides[1].notional, Some(200.0));
    assert_eq!(owner.emission.ordinal, 1);
    owner.refresh(1002);
    owner.persist_timer(None);
    assert_eq!(
        owner.emission.ordinal, 1,
        "benign clock-only refresh is coalesced"
    );
    owner.apply_and_record(&item(&s, 1, 1003), 1004, None);
    assert_eq!(
        owner.emission.current.unwrap().pre_input_assessed_at_us,
        1002
    );
    assert_eq!(owner.emission.ordinal, 2);
}
#[test]
fn changed_known_loss_time_is_material_even_when_numbers_are_already_suppressed() {
    let (mut owner, ingress, s) = setup();
    owner.apply_and_record(&item(&s, 1, 1000), 1000, None);
    loss(&ingress, &s, 1, 1100);
    owner.refresh(1100);
    owner.persist_timer(None);
    assert_eq!(owner.emission.ordinal, 2);
    assert_eq!(owner.view().unwrap().sides[1].notional, None);
    owner.refresh(1101);
    owner.persist_timer(None);
    assert_eq!(owner.emission.ordinal, 2);
    loss(&ingress, &s, 1, 1200);
    owner.refresh(1200);
    owner.persist_timer(None);
    assert_eq!(owner.emission.ordinal, 3);
    assert_eq!(
        owner.emission.current.unwrap().quality.loss_receive_time_us,
        1200
    );
}
#[test]
fn older_raw_flushes_coalesced_cached_clock_then_remains_a_noop() {
    let (mut owner, ingress, s) = setup();
    owner.apply_and_record(&item(&s, 1, 1000), 1000, None);
    loss(&ingress, &s, 2, 1100);
    owner.refresh(1100);
    owner.persist_timer(None);
    owner.refresh(1150);
    owner.persist_timer(None);
    assert_eq!(owner.emission.ordinal, 2);
    let cached = owner.view();
    assert!(owner.apply_and_record(&item(&s, 1, 1200), 1300, None));
    assert_eq!(owner.view(), cached);
    assert_eq!(owner.emission.ordinal, 4);
    assert_eq!(owner.emission.current.unwrap().quality.loss_generation, 2);
}
#[test]
fn ordinal_exhaustion_is_sticky_while_recording_is_off() {
    let (mut owner, _, s) = setup();
    owner.emission.ordinal = u64::MAX;
    owner.apply_and_record(&item(&s, 1, 1000), 1000, None);
    assert!(owner.emission.exhausted);
    assert_eq!(owner.emission.ordinal, u64::MAX);
    owner.refresh(1100);
    owner.persist_timer(None);
    assert!(owner.emission.exhausted);
}
#[test]
fn foreign_settings_never_create_frames_or_touch_current_quality() {
    let (mut owner, _, s) = setup();
    let foreign = Arc::new((*s).clone());
    assert!(!owner.apply_and_record(&item(&foreign, 1, 1000), 1000, None));
    assert_eq!(owner.emission.ordinal, 0);
    assert!(owner.emission.current.is_none());
}

#[test]
fn actual_full_recorder_refusal_has_zero_local_allocations_and_never_builds_context() {
    use v2_market_dataset::{BaseCaptureRunId, RecorderTestGate};
    struct Release(RecorderTestGate);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release();
        }
    }
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = true;
    c.observation_policy.companion_recording_enabled = true;
    c.observation_policy.liquidation_queue_capacity = 1;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    let mut owner = LiquidationOwner::new(&s, ingress.liquidation_loss());
    let work = item(&s, 1, 1000);
    owner.apply_and_record(&work, 1000, None);
    let mut ctx = owner.emission.current.unwrap();
    ctx.ordinal = 1;
    let root = std::env::temp_dir().join(format!(
        "v2-liquidation-full-allocation-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        s.clone(),
        BaseCaptureRunId::new("full-allocation").unwrap(),
        1,
        4,
        ObservationFamily::ForcedLiquidation,
    )
    .unwrap();
    let release = Release(gate);
    let first = recorder.try_record_liquidation_lazy(work.observation, s.clone(), || ctx);
    let (result, allocs) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            recorder.try_record_liquidation_lazy(work.observation, s.clone(), || {
                panic!("full queue must not materialize")
            })
        });
    let drops = recorder.status(ObservationFamily::ForcedLiquidation).drops;
    let (warm_result, warm_allocs) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            recorder.try_record_liquidation_lazy(work.observation, s.clone(), || {
                panic!("full control must not materialize")
            })
        });
    println!("liquidation_full_first_allocs={allocs} warm_allocs={warm_allocs}");
    let total_drops = recorder.status(ObservationFamily::ForcedLiquidation).drops;
    drop(release);
    let close = recorder.close();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(first, ObservationAdmission::Accepted);
    assert_eq!(result, ObservationAdmission::Full);
    assert_eq!(drops, 1);
    assert_eq!(warm_result, ObservationAdmission::Full);
    assert_eq!(warm_allocs, 0);
    assert_eq!(total_drops, 2);
    assert_eq!(allocs, 0);
    assert!(close.is_err());
}
