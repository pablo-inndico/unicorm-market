use super::*;
use crate::observation_pipeline::{
    cleanup::CleanupRoot,
    completion::{JoinDisposition, RecoveryWitness},
};
use std::{
    any::Any,
    sync::{atomic::AtomicUsize, mpsc},
    time::Duration,
};

fn clean_exit() -> ActorExit {
    ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
}

fn spin(root: &CleanupRoot, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !condition() {
        assert!(Instant::now() < deadline, "cleanup slot did not progress");
        root.step();
        thread::yield_now();
    }
}

#[test]
fn contended_handoff_uses_the_reserved_emergency_cell_without_losing_the_handle() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let slot = a.slot.clone();
    let held = slot.payload.try_lock().unwrap();
    let actor = a.spawn(JobPolicy::Leaf, |_| clean_exit()).unwrap();
    assert!(slot.emergency.get().is_some());
    b.cancel(Ok(()));
    spin(&root, || actor.receipt().read().is_some());
    assert!(matches!(
        actor.receipt().read(),
        Some(JoinDisposition::Joined(_))
    ));
    assert!(actor.receipt().failure().has_failure());
    drop(held);
    root.step();
    assert_eq!(root.free_slots(), 1, "an emergency slot is never reused");
}

struct OpaquePanic(Arc<AtomicUsize>);
impl Drop for OpaquePanic {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

#[test]
fn unexpected_actor_panic_is_joined_but_its_foreign_destructor_never_runs_on_scanner() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let slot = a.slot.clone();
    let dropped = Arc::new(AtomicUsize::new(0));
    let marker = dropped.clone();
    let a = a
        .spawn(JobPolicy::Leaf, |_| {
            std::panic::panic_any(OpaquePanic(marker))
        })
        .unwrap();
    let b = b.spawn(JobPolicy::Leaf, |_| clean_exit()).unwrap();
    spin(&root, || {
        a.receipt().read().is_some() && b.receipt().read().is_some()
    });
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    assert!(
        !matches!(a.receipt().read(), Some(JoinDisposition::Joined(exit)) if exit.cleanup_complete())
    );
    assert!(slot.quarantined.load(Ordering::Acquire));
    root.step();
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    let opaque = slot
        .payload
        .try_lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .take_panic_for_test()
        .unwrap();
    drop(opaque); // Explicit test-only disposal, outside the scanner.
    assert_eq!(dropped.load(Ordering::Acquire), 1);
    assert_eq!(root.free_slots(), 1);
}

#[test]
fn scanner_unwind_keeps_its_job_and_live_handle_rooted_while_other_slots_progress() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let slot = a.slot.clone();
    let dropped = Arc::new(AtomicUsize::new(0));
    let marker = dropped.clone();
    let (release, wait) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let a = a
        .spawn(JobPolicy::Leaf, move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(2));
            clean_exit()
        })
        .unwrap();
    let b = b.spawn(JobPolicy::Leaf, |_| clean_exit()).unwrap();
    slot.step(Instant::now(), || {
        std::panic::panic_any(OpaquePanic(marker))
    });
    spin(&root, || b.receipt().read().is_some());
    assert!(
        a.receipt().read().is_none(),
        "scanner panic is not a native join"
    );
    assert!(a.receipt().failure().has_failure());
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    // Test-only extraction makes the controlled fixture reapable. Production
    // leaves both the live handle and opaque value quarantined in the root.
    let (handle, opaque): (_, Box<dyn Any + Send>) = {
        let mut guard = slot.payload.try_lock().unwrap();
        let job = guard.as_mut().unwrap();
        (
            job.take_handle_for_test().unwrap(),
            job.take_panic_for_test().unwrap(),
        )
    };
    drop(release);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !handle.is_finished() {
        assert!(Instant::now() < deadline, "controlled actor did not finish");
        thread::yield_now();
    }
    handle.join().unwrap();
    drop(opaque);
    assert_eq!(dropped.load(Ordering::Acquire), 1);
    root.step();
    assert!(
        a.receipt().read().is_none(),
        "test extraction grants no terminal publication"
    );
    assert_eq!(root.free_slots(), 1);
}

#[test]
fn prepared_handle_handoff_and_drop_controls_do_not_allocate() {
    let root = CleanupRoot::isolated(2);
    let (a, b) = root.reserve_pair().unwrap();
    let handle = thread::spawn(clean_exit);
    let (actor, calls) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        a.spawn_with_factory(JobPolicy::Leaf, |_| Ok(handle))
            .unwrap()
    });
    assert_eq!(
        calls, 0,
        "rooting an already-spawned handle must not allocate"
    );
    let receipt = actor.receipt.clone();
    let (_, calls) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        drop(actor);
        drop(b);
    });
    assert_eq!(calls, 0, "stop/cancel Drop must never allocate");
    spin(&root, || receipt.read().is_some() && root.free_slots() == 2);

    let (a, b) = root.reserve_pair().unwrap();
    let slot = a.slot.clone();
    let held = slot.payload.try_lock().unwrap();
    let handle = thread::spawn(clean_exit);
    let (actor, calls) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        a.spawn_with_factory(JobPolicy::Leaf, |_| Ok(handle))
            .unwrap()
    });
    assert_eq!(calls, 0, "emergency handoff must not allocate either");
    drop(held);
    b.cancel(Ok(()));
    spin(&root, || actor.receipt().read().is_some());
}

#[test]
fn quarantined_owner_retries_only_failure_metadata_after_ledger_contention() {
    use crate::observation_pipeline::completion::{
        OwnerCompletion, ReleaseProbe,
        ledger::{CompletionLedger, LedgerRead},
    };
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let ledger = CompletionLedger::new();
    let (status, publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    let (owner, child) = root.reserve_pair().unwrap();
    let slot = owner.slot.clone();
    let child = child.spawn(JobPolicy::Leaf, |_| clean_exit()).unwrap();
    let gate = super::super::PayloadGate::new();
    let (a, _signal_a) = ReleaseProbe::pair();
    let (b, _signal_b) = ReleaseProbe::pair();
    let owner = owner
        .spawn(
            JobPolicy::owner(publisher, &child, gate.try_acquire().unwrap(), [a, b]),
            |_| panic!("controlled owner panic"),
        )
        .unwrap();
    ledger.with_lock_for_test(|| {
        spin(&root, || owner.receipt().read().is_some());
        root.step();
        assert!(!status.finished());
        assert!(matches!(ledger.try_snapshot(), LedgerRead::Delayed));
    });
    root.step();
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger stayed contended");
    };
    assert_eq!(
        snapshot.detected_failed_owners, 1,
        "quarantine must not erase detected failure"
    );
    assert_eq!(snapshot.completed_owners, 0);
    let first = snapshot.first_failure.unwrap();
    assert!(Arc::ptr_eq(&first.settings, &settings));
    assert_eq!(first.reason.as_str(), "cleanup actor panicked");
    assert!(!status.finished());
    assert!(gate.try_acquire().is_none());
    drop(
        slot.payload
            .try_lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .take_panic_for_test(),
    );
    spin(&root, || child.receipt().read().is_some());
}

#[test]
fn failed_owner_spawn_records_its_cause_and_stops_an_already_started_child() {
    use crate::observation_pipeline::completion::{
        OwnerCompletion, ReleaseProbe, ledger::CompletionLedger,
    };
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (status, publisher) = OwnerCompletion::pair(settings, CompletionLedger::new());
    let (owner, child) = root.reserve_pair().unwrap();
    let child = child
        .spawn(JobPolicy::Leaf, |running| {
            let deadline = Instant::now() + Duration::from_secs(2);
            while running.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::yield_now();
            }
            ActorExit::after_cleanup(
                if running.load(Ordering::Acquire) {
                    Err(BoundedFailure::new("orphan child"))
                } else {
                    Ok(())
                },
                RecoveryWitness::for_test(),
            )
        })
        .unwrap();
    let gate = super::super::PayloadGate::new();
    let (a, signal_a) = ReleaseProbe::pair();
    let (b, signal_b) = ReleaseProbe::pair();
    // No payload was constructed in this controlled failed-spawn fixture.
    signal_a.publish_after_teardown();
    signal_b.publish_after_teardown();
    let reason = BoundedFailure::new("controlled owner spawn failure");
    assert!(matches!(owner.spawn_with_factory(
        JobPolicy::owner(publisher, &child, gate.try_acquire().unwrap(), [a, b]),
        |_| Err(io::Error::other("controlled owner spawn failure")),
    ), Err(actual) if actual == reason));
    spin(&root, || child.receipt().read().is_some());
    assert!(
        child.receipt().read().unwrap().result().is_ok(),
        "owner abandonment left its child running"
    );
    assert!(
        status.failure().has_failure(),
        "spawn failure must be recorded before terminal completion"
    );
    spin(&root, || status.finished());
    assert_eq!(
        status.read(),
        Some(&JoinDisposition::NotSpawned(Err(reason)))
    );
    gate.try_acquire().unwrap().release();
}

#[test]
fn incomplete_owner_stops_child_and_keeps_original_cause_without_releasing_permission() {
    use crate::observation_pipeline::completion::{
        OwnerCompletion, ReleaseProbe,
        ledger::{CompletionLedger, LedgerRead},
    };
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let ledger = CompletionLedger::new();
    let (status, publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    let (owner, child) = root.reserve_pair().unwrap();
    let child = child
        .spawn(JobPolicy::Leaf, |running| {
            let deadline = Instant::now() + Duration::from_secs(2);
            while running.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::yield_now();
            }
            ActorExit::after_cleanup(
                if running.load(Ordering::Acquire) {
                    Err(BoundedFailure::new("orphan child"))
                } else {
                    Ok(())
                },
                RecoveryWitness::for_test(),
            )
        })
        .unwrap();
    let gate = super::super::PayloadGate::new();
    let (a, done_a) = ReleaseProbe::pair();
    let (b, done_b) = ReleaseProbe::pair();
    done_a.publish_after_teardown();
    done_b.publish_after_teardown();
    let reason = BoundedFailure::new("exact incomplete recorder failure");
    let owner = owner
        .spawn(
            JobPolicy::owner(publisher, &child, gate.try_acquire().unwrap(), [a, b]),
            move |_| ActorExit::incomplete(reason),
        )
        .unwrap();
    spin(&root, || {
        owner.receipt().read().is_some() && child.receipt().read().is_some()
    });
    assert!(
        child.receipt().read().unwrap().result().is_ok(),
        "incomplete owner left child running"
    );
    root.step();
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger unavailable");
    };
    assert_eq!(snapshot.detected_failed_owners, 1);
    assert_eq!(snapshot.completed_owners, 0);
    let first = snapshot.first_failure.unwrap();
    assert_eq!(first.reason, reason);
    assert!(Arc::ptr_eq(&first.settings, &settings));
    root.step();
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger unavailable");
    };
    assert_eq!(snapshot.detected_failed_owners, 1);
    assert!(!status.finished());
    assert!(
        gate.try_acquire().is_none(),
        "unrecovered owner cannot release a used permit"
    );
}
