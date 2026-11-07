use super::*;
use crate::observation_pipeline::completion::{
    ActorExit, BoundedFailure, JoinDisposition, RecoveryWitness,
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[path = "native_spec.rs"]
mod native_spec;

fn spin(root: &CleanupRoot, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !condition() {
        assert!(Instant::now() < deadline, "cleanup model did not progress");
        root.step();
        std::thread::yield_now();
    }
}

#[test]
fn reservations_cancel_without_fake_join_and_capacity_is_reusable() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    assert!(root.reserve_pair().is_none());
    let receipt = a.receipt();
    drop(a);
    b.cancel(Ok(()));
    spin(&root, || receipt.read().is_some());
    assert!(matches!(
        receipt.read(),
        Some(JoinDisposition::NotSpawned(Err(_)))
    ));
    assert_eq!(root.free_slots(), 2);
    assert!(root.reserve_pair().is_some());
}

#[test]
fn stalled_actor_does_not_stop_a_healthy_actual_join() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let (release, wait) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let a = a
        .spawn(jobs::JobPolicy::Leaf, move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(2));
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    let b = b
        .spawn(jobs::JobPolicy::Leaf, |_| {
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    spin(&root, || b.receipt().read().is_some());
    assert!(a.receipt().read().is_none());
    assert_eq!(root.free_slots(), 1);
    a.request_stop();
    let now = Instant::now();
    root.step_at(now);
    root.step_at(now + Duration::from_secs(6));
    assert!(a.receipt().failure().has_failure());
    assert!(a.receipt().read().is_none());
    drop(release);
    spin(&root, || a.receipt().read().is_some());
    assert!(
        a.receipt().read().unwrap().result().is_ok(),
        "diagnostic timeout cannot overwrite the actual native result"
    );
}

#[test]
fn a_dropped_permit_is_fail_closed_not_permission_for_another_payload() {
    let gate = PayloadGate::new();
    let permit = gate.try_acquire().unwrap();
    assert!(gate.try_acquire().is_none());
    permit.release();
    let permit = gate.try_acquire().unwrap();
    drop(permit);
    assert!(
        gate.try_acquire().is_none(),
        "only verified cleanup may release a used payload permit"
    );
}

#[test]
fn process_root_is_single_and_keeps_its_worker_handle() {
    let first = CleanupRoot::global().unwrap();
    let second = CleanupRoot::global().unwrap();
    assert!(std::ptr::eq(first, second));
    assert_eq!(first.slots.len(), PROCESS_SLOTS);
    assert!(first.worker.get().is_some());
    assert_eq!(WORKERS_STARTED.load(Ordering::Acquire), 1);
}

#[test]
fn spawn_failure_is_not_spawned_and_does_not_consume_a_slot_forever() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let receipt = a.receipt();
    let result = a.spawn_with_factory(jobs::JobPolicy::Leaf, |_| {
        Err(std::io::Error::other("controlled spawn failure"))
    });
    assert!(
        matches!(result, Err(reason) if reason == BoundedFailure::new("controlled spawn failure"))
    );
    b.cancel(Ok(()));
    spin(&root, || receipt.read().is_some());
    assert!(matches!(
        receipt.read(),
        Some(JoinDisposition::NotSpawned(Err(_)))
    ));
    assert_eq!(root.free_slots(), 2);
}

#[test]
fn owner_actual_join_waits_for_child_and_both_release_fences_without_holding_up_b() {
    use crate::observation_pipeline::completion::{
        OwnerCompletion, ReleaseProbe, ledger::CompletionLedger,
    };
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let root = CleanupRoot::isolated(4);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let ledger = CompletionLedger::new();
    let gate = PayloadGate::new();
    let permit = gate.try_acquire().unwrap();
    let (probe_a, signal_a) = ReleaseProbe::pair();
    let (probe_b, signal_b) = ReleaseProbe::pair();
    let (status, publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    let (owner, child) = root.reserve_pair().unwrap();
    let (release, wait) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let child = child
        .spawn(jobs::JobPolicy::Leaf, move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(2));
            ActorExit::after_cleanup(
                Err(BoundedFailure::new("child recording failure")),
                RecoveryWitness::for_test(),
            )
        })
        .unwrap();
    let policy = jobs::JobPolicy::owner(publisher, &child, permit, [probe_a, probe_b]);
    let owner = owner
        .spawn(policy, |_| {
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    spin(&root, || owner.receipt().read().is_some());
    assert!(
        !status.finished(),
        "actual owner join does not imply child cleanup"
    );
    assert!(gate.try_acquire().is_none());

    let (healthy_status, publisher) = OwnerCompletion::pair(settings, ledger);
    let healthy_gate = PayloadGate::new();
    let (probe_a, done_a) = ReleaseProbe::pair();
    let (probe_b, done_b) = ReleaseProbe::pair();
    done_a.publish_after_teardown();
    done_b.publish_after_teardown();
    let (healthy_owner, healthy_child) = root.reserve_pair().unwrap();
    let healthy_child = healthy_child
        .spawn(jobs::JobPolicy::Leaf, |_| {
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    let healthy_owner = healthy_owner
        .spawn(
            jobs::JobPolicy::owner(
                publisher,
                &healthy_child,
                healthy_gate.try_acquire().unwrap(),
                [probe_a, probe_b],
            ),
            |_| ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test()),
        )
        .unwrap();
    spin(&root, || healthy_status.finished());
    healthy_gate.try_acquire().unwrap().release();
    assert!(healthy_owner.receipt().read().is_some());
    assert!(!status.finished(), "stalled A must not stop healthy B");
    drop(release);
    spin(&root, || child.receipt().read().is_some());
    assert!(
        !status.finished(),
        "both payload destruction fences are still required"
    );
    signal_a.publish_after_teardown();
    root.step();
    assert!(!status.finished(), "one fence is insufficient");
    signal_b.publish_after_teardown();
    spin(&root, || status.finished());
    assert_eq!(
        status.read().unwrap().result(),
        Err(BoundedFailure::new("child recording failure"))
    );
    gate.try_acquire().unwrap().release();
    assert_eq!(root.free_slots(), 4);
}

#[test]
fn failed_pair_reservation_cancels_its_partial_acquisition() {
    let root = CleanupRoot::isolated(3);
    let (a, b) = root.reserve_pair().unwrap();
    assert!(root.reserve_pair().is_none());
    root.step();
    assert_eq!(
        root.free_slots(),
        1,
        "partial reservation must be reusable after NotSpawned publication"
    );
    drop(a);
    drop(b);
    spin(&root, || root.free_slots() == 3);
}

#[test]
fn cleanup_scaffold_fixed_metadata_and_stack_charge_are_bounded() {
    // Slot includes BOTH normal and emergency inline Job storage. Charge two
    // receipts/owner cells/ledgers per slot conservatively, plus Arc headers.
    // This excludes actor stacks, Settings heap data and ordinary payloads:
    // their coupled one-payload/load proof belongs to the integration gate.
    let slot_bytes = std::mem::size_of::<slots::Slot>();
    let fixed_charge = CleanupRoot::fixed_metadata_and_stack_charge();
    eprintln!(
        "cleanup fixed charge={fixed_charge} bytes, slot={slot_bytes} bytes, slots={PROCESS_SLOTS}, scanner stack=131072 bytes"
    );
    assert!(
        fixed_charge < 4 * 1024 * 1024,
        "fixed metadata/stack budget exceeded"
    );
}
