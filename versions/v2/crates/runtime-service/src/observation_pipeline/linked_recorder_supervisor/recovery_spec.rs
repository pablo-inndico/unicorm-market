use super::super::{
    finalization::FailureSummary,
    worker::{self, RecoveryPoint, SupervisorState},
};
use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use v2_market_observation::ObservationFamily;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn fixture(label: &str) -> (LinkedRecorderSupervisor, std::path::PathBuf) {
    let settings = settings();
    let root = std::env::temp_dir().join(format!(
        "v2-supervisor-recovery-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    let base = Arc::new(RwLock::new(base_status(&settings, label)));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings,
        Some(base),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, label);
    active.recorder = None;
    (supervisor, root)
}

#[test]
fn poisoned_publication_cannot_keep_a_retained_ready_snapshot() {
    let (supervisor, root) = fixture("poison-visible");
    let mut retained = wait_for_capture(&supervisor, "poison-visible");
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _owned = supervisor.state.write().unwrap();
            panic!("controlled publication poison");
        }))
        .is_err()
    );
    let _ = supervisor.refresh_snapshot(&mut retained);
    let falsely_ready = retained.state == LinkedRecorderState::Ready;
    retained.recorder = None;
    // Baseline cleanup only: recover the otherwise stranded publication alias
    // so a failing regression cannot detach a live legacy supervisor.
    let previous = supervisor
        .state
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .recorder
        .take();
    drop(previous);
    let _ = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(supervisor.is_finished());
    fs::remove_dir_all(root).unwrap();
    assert!(
        !falsely_ready,
        "publication poison kept the operator's retained state Ready"
    );
}

#[test]
fn poisoned_publication_shutdown_recovers_its_owned_alias_and_preserves_failure() {
    let (supervisor, root) = fixture("poison-shutdown");
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _owned = supervisor.state.write().unwrap();
            panic!("controlled publication poison during shutdown");
        }))
        .is_err()
    );
    let first = supervisor.stop_and_join(Duration::from_secs(2));
    let actually_finished = supervisor.is_finished();
    // Release only the old broken implementation's stranded reference, after
    // recording the actual result. The fixed implementation needs no rescue.
    let previous = supervisor
        .state
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .recorder
        .take();
    drop(previous);
    let _ = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(supervisor.is_finished());
    fs::remove_dir_all(root).unwrap();
    assert!(
        actually_finished,
        "poisoned published state stranded native recorder ownership"
    );
    assert!(first.unwrap_err().contains("published state poisoned"));
}

fn context(label: &str) -> SupervisorState {
    let settings = settings();
    let root = std::env::temp_dir().join(format!(
        "v2-retained-supervisor-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    SupervisorState {
        export: None,
        base_status: Some(Arc::new(RwLock::new(base_status(&settings, label)))),
        root,
        settings,
        running: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        faulted: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        published: Arc::new(RwLock::new(super::super::LinkedRecorderSnapshot {
            recorder: None,
            state: LinkedRecorderState::BaseCaptureUnavailable,
        })),
        authority: CaptureBindingAuthority::default(),
        recorder: None,
        epoch_handoff: None,
        seal: None,
        exclusive: None,
        active_capture: None,
        failed_capture: None,
        retiring: None,
        epoch_retired: false,
        epoch_failure_reported: false,
        health_reported: false,
        close_reported: false,
        publication_failure_reported: false,
        disposal_failed: false,
        panic: None,
        failures: FailureSummary::default(),
        failure_receipt: None,
    }
}

fn acquire(context: &mut SupervisorState, label: &str) {
    let recorder = crate::observation_pipeline::linked_recorder::start_linked_recorder(
        &context.root,
        &context.settings,
        BaseCaptureRunId::new(label).unwrap(),
    )
    .unwrap();
    context.recorder = Some(Arc::new(recorder));
    context.active_capture = Some(BaseCaptureRunId::new(label).unwrap());
    context.authority.publish(context.recorder.clone());
    assert!(context.publish(LinkedRecorderState::Ready, false));
}

const INCOMPLETE_JOIN_CHILD: &str = "observation_pipeline::linked_recorder_supervisor::tests::recovery_spec::incomplete_join_result_owned_child";

#[test]
fn orphan_recovery_requires_actual_child_join_and_cannot_manufacture_its_missing_witness() {
    crate::observation_pipeline_spec::diagnostic_unit_child(INCOMPLETE_JOIN_CHILD, || {
        panic!("parent wrapper must not execute intentional quarantine control")
    });
}

#[test]
#[ignore = "only executed by its owned exact fault-control wrapper"]
fn incomplete_join_result_owned_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(
        INCOMPLETE_JOIN_CHILD,
        orphan_recovery_requires_actual_child_join_and_cannot_manufacture_its_missing_witness_body,
    );
}

fn orphan_recovery_requires_actual_child_join_and_cannot_manufacture_its_missing_witness_body() {
    use crate::observation_pipeline::completion::{ActorExit, BoundedFailure};
    let mut retained = context("orphan-joined");
    acquire(&mut retained, "orphan-joined");
    let root = retained.root.clone();
    let settings = retained.settings.clone();
    let authority = retained.authority.clone();
    let published = retained.published.clone();
    let (release, wait_release) = std::sync::mpsc::channel();
    let native = std::thread::spawn(move || {
        let _ = wait_release.recv_timeout(Duration::from_secs(5));
        ActorExit::incomplete(BoundedFailure::new("controlled unknown child teardown"))
    });
    let mut facade = LinkedRecorderSupervisor::from_test_handle(native);
    facade.state = published;
    drop(retained); // original Arc is still owned by publication and epoch
    let mut orphan = None;
    facade.recover_exited(&settings, &authority, &mut orphan);
    let refused_before_join = orphan.is_none();
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !facade.is_finished() {
        assert!(
            Instant::now() < deadline,
            "controlled child did not actually join"
        );
        std::thread::yield_now();
    }
    while !authority.is_quiescent() || facade.state.read().unwrap().recorder.is_some() {
        facade.recover_exited(&settings, &authority, &mut orphan);
        assert!(
            Instant::now() < deadline,
            "known orphan resources were not reaped"
        );
        std::thread::yield_now();
    }
    // One extra step completes exclusive close after the epoch becomes empty.
    facade.recover_exited(&settings, &authority, &mut orphan);
    let stored = v2_market_dataset::read_observation_family(
        &root,
        &BaseCaptureRunId::new("orphan-joined").unwrap(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    assert!(refused_before_join);
    assert!(stored.incomplete.is_some());
    assert!(
        !facade.recovery_complete(),
        "parent reaping cannot forge child recovery proof"
    );
    assert!(facade.stop_and_join(Duration::ZERO).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loop_then_cleanup_unwind_retains_the_same_settings_and_original_recorder_until_close() {
    for loop_point in [RecoveryPoint::Acquired, RecoveryPoint::Published] {
        for cleanup_point in [
            RecoveryPoint::EpochTransferred,
            RecoveryPoint::Exclusive,
            RecoveryPoint::Closed,
        ] {
            let mut context = context("double-unwind");
            let full_settings = context.settings.clone();
            let mut loop_panics = 0;
            let mut cleanup_panics = 0;
            worker::drive(&mut context, &mut |point| {
                if point == loop_point && loop_panics == 0 {
                    loop_panics += 1;
                    panic!("controlled loop unwind with retained owner");
                }
                if point == cleanup_point && cleanup_panics == 0 {
                    cleanup_panics += 1;
                    panic!("controlled cleanup unwind with retained owner");
                }
            });
            assert_eq!((loop_panics, cleanup_panics), (1, 1));
            assert!(Arc::ptr_eq(&context.settings, &full_settings));
            assert!(context.faulted.load(Ordering::Acquire));
            assert!(!context.running.load(Ordering::Acquire));
            assert!(context.authority.is_quiescent());
            assert!(
                context.recorder.is_none()
                    && context.epoch_handoff.is_none()
                    && context.exclusive.is_none()
            );
            let family_root = ObservationRecorderSet::family_root(
                &context.root,
                full_settings.revision(),
                full_settings.fingerprint(),
                &BaseCaptureRunId::new("double-unwind").unwrap(),
                ObservationFamily::HistoricalOpenInterest,
            );
            assert!(family_root.join("INCOMPLETE.json").exists());
            let reason = context.failures.finish().unwrap_err();
            assert!(reason.contains("loop panicked"));
            assert!(
                reason.contains("failure_events=3;"),
                "retry duplicated or erased a retained diagnostic: {reason}"
            );
            fs::remove_dir_all(context.root).unwrap();
        }
    }
}

#[test]
fn pending_alias_and_epoch_binding_cannot_transfer_final_recorder_drop_to_a_reader() {
    let mut context = context("retained-alias");
    acquire(&mut context, "retained-alias");
    let original = context.recorder.as_ref().unwrap().clone();
    let binding = context.authority.bind_exact("retained-alias");
    context.retiring = Some(LinkedRecorderState::RecorderUnavailable);
    assert!(!context.retire_step(&mut |_| {}));
    assert!(!context.epoch_retired);
    assert!(Arc::ptr_eq(context.recorder.as_ref().unwrap(), &original));
    drop(binding);
    assert!(!context.retire_step(&mut |_| {}));
    assert!(context.epoch_retired);
    assert!(context.epoch_handoff.is_none());
    assert!(context.exclusive.is_none());
    assert!(Arc::ptr_eq(context.recorder.as_ref().unwrap(), &original));
    drop(original);
    assert!(context.retire_step(&mut |_| {}));
    assert!(context.authority.is_quiescent());
    context.failures.finish().unwrap();
    fs::remove_dir_all(context.root).unwrap();
}

#[test]
fn fatal_state_revokes_retained_ready_even_while_the_publication_lock_is_busy() {
    let (supervisor, root) = fixture("busy-fatal");
    let mut retained = wait_for_capture(&supervisor, "busy-fatal");
    let original = retained.recorder.as_ref().unwrap().clone();
    let held = supervisor.state.write().unwrap();
    supervisor.faulted.store(true, Ordering::Release);
    assert!(!supervisor.refresh_snapshot(&mut retained));
    assert_eq!(retained.state, LinkedRecorderState::RecorderUnavailable);
    assert!(Arc::ptr_eq(retained.recorder.as_ref().unwrap(), &original));
    drop(held);
    drop(original);
    retained.recorder = None;
    supervisor.stop_and_join(Duration::from_secs(2)).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn retirement_reprobes_latest_capture_instead_of_installing_stale_queued_b() {
    let settings = settings();
    let root = std::env::temp_dir().join(format!(
        "v2-latest-capture-{}",
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let base = Arc::new(RwLock::new(base_status(&settings, "latest-a")));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings.clone(),
        Some(base.clone()),
        CaptureBindingAuthority::default(),
    );
    let mut a = wait_for_capture(&supervisor, "latest-a");
    *base.write().unwrap() = base_status(&settings, "stale-b");
    let deadline = Instant::now() + Duration::from_secs(2);
    while supervisor
        .try_snapshot()
        .is_none_or(|snapshot| snapshot.recorder.is_some())
    {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    *base.write().unwrap() = base_status(&settings, "latest-c");
    a.recorder = None;
    let mut c = wait_for_capture(&supervisor, "latest-c");
    assert_eq!(c.state, LinkedRecorderState::Ready);
    c.recorder = None;
    supervisor.stop_and_join(Duration::from_secs(2)).unwrap();
    let stale = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &BaseCaptureRunId::new("stale-b").unwrap(),
        ObservationFamily::HistoricalOpenInterest,
    );
    assert!(
        !stale.exists(),
        "retirement installed a stale intermediate capture"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unexpected_distinct_published_owner_is_quarantined_not_dropped_or_overwritten() {
    let mut a = context("owned-a");
    let mut b = context("foreign-b");
    acquire(&mut a, "owned-a");
    acquire(&mut b, "foreign-b");
    a.published.write().unwrap().recorder = b.recorder.clone();
    a.retiring = Some(LinkedRecorderState::RecorderUnavailable);
    assert!(!a.retire_step(&mut |_| {}));
    assert_eq!(a.active_capture.as_ref().unwrap().as_str(), "owned-a");
    assert!(a.faulted.load(Ordering::Acquire));
    assert!(Arc::ptr_eq(
        a.published.read().unwrap().recorder.as_ref().unwrap(),
        b.recorder.as_ref().unwrap()
    ));
    assert!(!a.epoch_retired);
    // Test-only repair of an otherwise permanently quarantined invariant fault.
    a.published.write().unwrap().recorder = a.recorder.clone();
    assert!(a.retire_step(&mut |_| {}));
    assert!(b.retire_step(&mut |_| {}));
    assert!(
        a.failures
            .finish()
            .unwrap_err()
            .contains("ownership mismatch")
    );
    b.failures.finish().unwrap();
    fs::remove_dir_all(a.root).unwrap();
    fs::remove_dir_all(b.root).unwrap();
}

#[test]
fn secondary_panic_disposal_is_retained_once_without_automatic_destructor_retry() {
    struct Secondary(Arc<std::sync::atomic::AtomicU64>);
    impl Drop for Secondary {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::AcqRel);
        }
    }
    struct Primary(Arc<std::sync::atomic::AtomicU64>);
    impl Drop for Primary {
        fn drop(&mut self) {
            std::panic::panic_any(Secondary(self.0.clone()));
        }
    }
    let mut context = context("quarantined-panic");
    acquire(&mut context, "quarantined-panic");
    let disposals = Arc::new(std::sync::atomic::AtomicU64::new(0));
    context.recover_panic(
        Box::new(Primary(disposals.clone())),
        "controlled primary panic",
    );
    assert!(context.disposal_failed);
    assert!(context.panic.is_some());
    assert!(context.faulted.load(Ordering::Acquire));
    assert_eq!(disposals.load(Ordering::Acquire), 0);
    assert!(
        !context
            .recorder
            .as_ref()
            .unwrap()
            .status(ObservationFamily::HistoricalOpenInterest)
            .complete
    );
    // Only this test explicitly disposes its known safe secondary. Production
    // drive never retries this opaque Drop and cannot return a finished witness.
    drop(std::mem::ManuallyDrop::into_inner(
        context.panic.take().unwrap(),
    ));
    assert_eq!(disposals.load(Ordering::Acquire), 1);
    assert!(context.retire_step(&mut |_| {}));
    assert!(
        context
            .failures
            .finish()
            .unwrap_err()
            .contains("controlled primary panic")
    );
    fs::remove_dir_all(context.root).unwrap();
}

#[test]
fn blocked_opaque_disposal_revokes_ready_without_blocking_another_supervisors_actual_join() {
    use std::sync::mpsc;
    struct Primary {
        entered: mpsc::SyncSender<()>,
        release: mpsc::Receiver<()>,
    }
    impl Drop for Primary {
        fn drop(&mut self) {
            let _ = self.entered.try_send(());
            let _ = self.release.recv();
        }
    }
    struct Release(Option<mpsc::SyncSender<()>>);
    impl Release {
        fn release(&mut self) {
            if let Some(send) = self.0.take() {
                let _ = send.try_send(());
            }
        }
    }
    impl Drop for Release {
        fn drop(&mut self) {
            self.release();
        }
    }
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    let mut release = Release(Some(release));
    let mut context = context("blocked-disposal");
    let root = context.root.clone();
    let faulted = context.faulted.clone();
    let published = context.published.clone();
    let actor = std::thread::spawn(move || {
        let mut payload = Some(Primary {
            entered,
            release: wait_release,
        });
        worker::drive(&mut context, &mut |point| {
            if point == RecoveryPoint::Published {
                std::panic::panic_any(payload.take().unwrap());
            }
        });
        crate::observation_pipeline::completion::ActorExit::after_cleanup(
            context.failures.finish().map_err(|reason| {
                crate::observation_pipeline::completion::BoundedFailure::new(&reason)
            }),
            crate::observation_pipeline::completion::RecoveryWitness::for_test(),
        )
    });
    let mut supervisor = LinkedRecorderSupervisor::from_test_handle(actor);
    supervisor.faulted = faulted;
    supervisor.state = published;
    let entered = wait_entered.recv_timeout(Duration::from_secs(2));
    let observed = supervisor.try_snapshot().map(|snapshot| snapshot.state);
    let early = supervisor.stop_and_join(Duration::ZERO);
    let retained_handle = supervisor.monitor.receipt().read().is_none();
    let (healthy, healthy_root) = fixture("independent-healthy");
    let healthy_result = healthy.stop_and_join(Duration::from_secs(2));
    let healthy_joined = healthy.is_finished();
    release.release();
    let actual = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(supervisor.is_finished());
    assert!(
        entered.is_ok(),
        "controlled panic did not reach actor-local Drop"
    );
    assert_eq!(observed, Some(LinkedRecorderState::RecorderUnavailable));
    assert!(early.unwrap_err().contains("timed out"));
    assert!(retained_handle, "timeout lost native ownership");
    assert!(healthy_result.is_ok() && healthy_joined);
    assert!(actual.unwrap_err().contains("loop panicked"));
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(healthy_root).unwrap();
}
