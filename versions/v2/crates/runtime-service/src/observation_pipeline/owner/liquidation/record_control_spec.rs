use super::*;
use v2_market_dataset::{ObservationRecorderSet, RecorderTestGate, replay_liquidation_family};
use v2_market_observation::LimitationCode as L;
#[path = "record_queue_spec.rs"]
mod queue;

fn verify(f: &mut Fixture) -> ObservationFamilyCapture {
    let expected = f.state.liquidation.view();
    let data = f.capture();
    assert!(data.incomplete.is_none());
    assert_eq!(
        replay_liquidation_family(&f.root, &f.id, &f.state.settings).unwrap(),
        expected
    );
    data
}
#[test]
fn busy_recovery_poison_and_busy_after_poison_reconstruct_actual_read_outcomes() {
    let mut f = Fixture::new();
    f.publish(1, crate::now_us() - 1000);
    f.consume();
    let tracker = f.state.ingress.liquidation_loss().unwrap();
    let now = f.state.liquidation.view().unwrap().assessed_at_us;
    tracker.with_lock_for_test(|| f.state.refresh_unit(now + 1, &mut |_| {}));
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::SourceSaturated)
    );
    f.state.refresh_unit(now + 2, &mut |_| {});
    assert_eq!(
        f.state.liquidation.view().unwrap().sides[1].notional,
        Some(200.0)
    );
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tracker.with_lock_for_test(|| panic!("controlled recorded quality poison"))
    }));
    assert!(poisoned.is_err());
    f.state.refresh_unit(now + 3, &mut |_| {});
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::SourceUnavailable)
    );
    tracker.with_existing_poison_for_test(|| f.state.refresh_unit(now + 4, &mut |_| {}));
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::SourceSaturated)
    );
    f.state.refresh_unit(now + 5, &mut |_| {});
    assert!(tracker.snapshot().is_err());
    let data = verify(&mut f);
    assert_eq!(data.records.len(), 6);
    assert_eq!(f.state.families[3].observed, 1);
}
#[test]
fn legacy_and_rejected_future_input_preserve_quality_until_new_generation_resets_clock() {
    let mut f = Fixture::new();
    let mut legacy = item(&f.state.settings, 1, crate::now_us() - 1000);
    legacy.observation.payload = ObservationPayload::ForcedLiquidation {
        side: v2_market_observation::TradeSide::Sell,
        price: 999.0,
        original_quantity: 7.0,
        filled_quantity: 2.0,
        partial_coverage: true,
    };
    assert_eq!(
        f.state.ingress.try_publish(legacy),
        crate::observation_pipeline::ingress::IngressOutcome::Accepted
    );
    f.consume();
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::UnsupportedRoute)
    );
    f.publish(1, crate::now_us() + 10_000_000);
    f.consume();
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::InvalidProviderValue)
    );
    assert_eq!(f.state.families[3].observed, 1);
    let future = f.state.liquidation.view().unwrap().assessed_at_us
        + f.state.settings.operation_profile().policy.fast_window_us / 2;
    f.state.refresh_unit(future, &mut |_| {});
    f.publish(2, crate::now_us() - 1000);
    f.consume();
    assert_eq!(
        f.state.liquidation.view().unwrap().sides[1].notional,
        Some(200.0)
    );
    let data = verify(&mut f);
    let last = data
        .records
        .iter()
        .filter_map(|r| r.liquidation.as_deref())
        .max_by_key(|c| c.ordinal)
        .unwrap();
    assert!(last.pre_input_assessed_at_us > last.result.assessed_at_us);
    assert_eq!(last.owner_generation, 2);
}
#[test]
fn delayed_and_future_loss_changes_remain_material_without_clock_fabrication() {
    let mut f = Fixture::new();
    let received = crate::now_us() - 10_000;
    f.publish(1, received);
    f.consume();
    let now = f.state.liquidation.view().unwrap().assessed_at_us;
    let s = f.state.settings.clone();
    for (step, loss_time) in [received + 1, now + 5000, now + 6000]
        .into_iter()
        .enumerate()
    {
        let source = item(&s, 1, loss_time).observation.header.sample.source;
        assert!(f.state.ingress.record_scoped_liquidation_loss(
            ObservationIngressLoss {
                family: FAMILY,
                source_generation: 1,
                provider_sequence: 0,
                event_time_us: loss_time,
                receive_time_us: loss_time
            },
            source,
            &s
        ));
        f.state.refresh_unit(now + step as u64 + 1, &mut |_| {});
    }
    assert_eq!(f.state.liquidation.view().unwrap().assessed_at_us, now + 3);
    assert_eq!(f.state.liquidation.view().unwrap().sides[1].notional, None);
    let data = verify(&mut f);
    assert_eq!(data.records.len(), 4);
    assert_eq!(data.losses.len(), 3);
}
#[test]
fn recorder_refusal_does_not_change_live_arithmetic_or_allocate_in_the_owner() {
    use crate::observation_pipeline::owner::liquidation::LiquidationOwner;
    struct Release(RecorderTestGate);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release();
        }
    }
    let mut f = Fixture::new();
    let s = f.state.settings.clone();
    let tracker = f.state.ingress.liquidation_loss();
    let mut without_recorder = LiquidationOwner::new(&s, tracker);
    let root = f.root.join("blocked");
    let id = BaseCaptureRunId::new("blocked").unwrap();
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        s.clone(),
        id.clone(),
        32,
        8,
        FAMILY,
    )
    .unwrap();
    let release = Release(gate);
    let capacity = s.candidate().observation_policy.liquidation_queue_capacity;
    for index in 0..capacity {
        let work = item(&s, 1, 1000 + index as u64);
        assert!(
            f.state
                .liquidation
                .apply_and_record(&work, 2000, Some(&recorder))
        );
        without_recorder.apply_and_record(&work, 2000, None);
    }
    let work = item(&s, 1, 1000 + capacity as u64);
    without_recorder.apply_and_record(&work, 2000, None);
    let (_, allocs) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        f.state
            .liquidation
            .apply_and_record(&work, 2000, Some(&recorder))
    });
    let expected = without_recorder.view();
    let actual = f.state.liquidation.view();
    let drops = recorder.status(FAMILY).drops;
    drop(release);
    let close = recorder.close();
    assert_eq!(actual, expected);
    assert_eq!(drops, 1);
    assert_eq!(allocs, 0);
    assert!(close.is_err());
    assert!(replay_liquidation_family(&root, &id, &s).is_err());
}
#[test]
fn rotation_consumes_retained_a_item_into_a_before_b_can_become_ready() {
    let mut f = Fixture::new();
    f.publish(1, crate::now_us() - 2000);
    f.consume();
    f.publish(1, crate::now_us() - 1000);
    f.state.current = f.state.receiver.try_next();
    assert_eq!(
        f.state.current.as_ref().unwrap().capture_binding.id(),
        Some(&f.id)
    );
    let b = BaseCaptureRunId::new("liquidation-owner-record-b").unwrap();
    f.base.write().unwrap().capture_run_id = b.as_str().into();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        f.state.supervisor.refresh_snapshot(&mut f.state.recorder);
        if f.state.recorder.recorder.is_none() && !f.state.authority.has_active_epoch() {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(!f.state.authority.is_quiescent());
    assert!(
        f.state
            .current
            .as_ref()
            .unwrap()
            .capture_binding
            .recorder()
            .is_some()
    );
    f.state.process_current_unit(&mut |_| {});
    let expected_a = f.state.liquidation.view();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        f.state.supervisor.refresh_snapshot(&mut f.state.recorder);
        let binding = f.state.authority.bind_exact(b.as_str());
        let ready = binding.recorder().is_some() && f.state.recorder.recorder.is_some();
        drop(binding);
        if ready {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    f.publish(1, crate::now_us() - 1000);
    f.consume();
    let a = f.capture();
    let other = read_observation_family(
        &f.root,
        &b,
        f.state.settings.revision(),
        f.state.settings.fingerprint(),
        FAMILY,
    )
    .unwrap();
    assert_eq!(a.records.len(), 2);
    assert_eq!(other.records.len(), 1);
    assert_eq!(
        replay_liquidation_family(&f.root, &f.id, &f.state.settings).unwrap(),
        expected_a
    );
    assert!(
        replay_liquidation_family(&f.root, &b, &f.state.settings).is_err(),
        "a later capture cannot reset its ordinal prefix"
    );
}
