use super::*;
use crate::observation::{BaseCaptureRunId, RecorderTestGate, read_observation_family};
use std::{fs, path::PathBuf, sync::atomic::AtomicU64, thread};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn fixture_input(label: &str) -> (PathBuf, SharedSettingsSnapshot) {
    let root = std::env::temp_dir().join(format!(
        "v2-retained-shutdown-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    (root, settings)
}

fn fixture(label: &str) -> (ObservationRecorderSet, PathBuf) {
    let (root, settings) = fixture_input(label);
    let recorder = ObservationRecorderSet::start(
        root.clone(),
        settings,
        BaseCaptureRunId::new("retained-shutdown").unwrap(),
        2,
        2,
    )
    .unwrap();
    (recorder, root)
}

struct ReleaseOnDrop(RecorderTestGate);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[test]
fn consumed_native_worker_error_survives_repeated_shutdown_calls() {
    let (mut recorder, root) = fixture("native-error");
    // The disabled family has no worker to replace or orphan. Inject exactly
    // one owned native worker result without a provider or filesystem failure.
    let family = &mut recorder.families[1];
    let lifecycle = family.lifecycle.get_mut().unwrap();
    assert!(lifecycle.handle.is_none());
    lifecycle.handle = Some(thread::spawn(|| {
        Err("controlled native worker failure".to_owned())
    }));
    let first = recorder.shutdown().unwrap_err();
    assert!(first.contains("controlled native worker failure"));
    let second = recorder.shutdown();
    assert_eq!(
        second,
        Err(first),
        "consuming the handle cannot consume its failure result"
    );
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn completed_failed_shutdown_and_drop_do_not_repeat_terminal_marker_io() {
    let (mut recorder, root) = fixture("no-marker-retry");
    recorder.mark_accounting_failed(ObservationFamily::ExecutedTrade);
    let first = recorder.shutdown().unwrap_err();
    let stored = read_observation_family(
        &root,
        recorder.base_capture_run_id(),
        recorder.settings.revision(),
        recorder.settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert!(stored.incomplete.is_some());
    let retired = root.with_extension("retired");
    fs::rename(&root, &retired).unwrap();
    assert_eq!(recorder.shutdown(), Err(first));
    drop(recorder);
    let recreated = root.exists();
    if recreated {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::remove_dir_all(retired).unwrap();
    assert!(
        !recreated,
        "a completed retry/Drop recreated an already-finalized capture"
    );
}

#[test]
fn family_start_is_refused_after_shutdown_commences() {
    let (mut recorder, root) = fixture("start-after-close");
    recorder.shutdown().unwrap();
    let result = recorder.try_start_missing_family(ObservationFamily::RpiDepth);
    let started = recorder.families[1]
        .lifecycle
        .get_mut()
        .unwrap()
        .handle
        .is_some();
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
    assert_eq!(result, Ok(false), "closed recorder accepted family restart");
    assert!(!started, "shutdown created a new native handle");
}

#[test]
fn shutdown_stays_send_sync_and_successful_in_place_close_is_idempotent() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ObservationRecorderSet>();
    let (mut recorder, root) = fixture("clean-in-place");
    assert!(!recorder.shutdown_complete());
    let settings = recorder.settings.clone();
    recorder.close_in_place().unwrap();
    assert!(recorder.shutdown_complete());
    assert!(std::sync::Arc::ptr_eq(&settings, &recorder.settings));
    recorder.close_in_place().unwrap();
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unwind_before_join_retains_the_handle_and_refuses_new_family_start_without_io() {
    let (root, settings) = fixture_input("before-join");
    let (mut recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings,
        BaseCaptureRunId::new("retained-shutdown").unwrap(),
        2,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let release = ReleaseOnDrop(gate);
    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        recorder.shutdown_observed(|point| {
            if point == ShutdownPoint::BeforeJoin(ObservationFamily::ExecutedTrade) {
                panic!("controlled pre-join unwind");
            }
        })
    }));
    assert!(interrupted.is_err());
    assert!(!recorder.shutdown_complete());
    assert!(
        recorder.families[0]
            .lifecycle
            .get_mut()
            .unwrap()
            .handle
            .is_some()
    );
    assert!(
        recorder.families.iter_mut().all(|family| family
            .lifecycle
            .get_mut()
            .unwrap()
            .sender
            .is_none()),
        "all senders must close before the first join"
    );
    let retired = root.with_extension("retired");
    fs::rename(&root, &retired).unwrap();
    assert_eq!(
        recorder.try_start_missing_family(ObservationFamily::RpiDepth),
        Ok(false)
    );
    assert!(!root.exists(), "a refused start performed I/O");
    fs::rename(&retired, &root).unwrap();
    drop(release);
    let result = recorder.close_in_place();
    assert!(result.unwrap_err().contains(INTERRUPTED));
    assert!(recorder.shutdown_complete());
    assert!(
        recorder.families.iter_mut().all(|family| family
            .lifecycle
            .get_mut()
            .unwrap()
            .handle
            .is_none())
    );
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unwind_after_join_keeps_the_native_error_and_never_joins_that_worker_twice() {
    let (mut recorder, root) = fixture("after-join");
    recorder.families[1].lifecycle.get_mut().unwrap().handle =
        Some(thread::spawn(|| Err("exact joined failure".to_owned())));
    assert!(
        catch_unwind(AssertUnwindSafe(|| recorder.shutdown_observed(|point| {
            if point == ShutdownPoint::AfterJoin(ObservationFamily::RpiDepth) {
                panic!("controlled post-join unwind");
            }
        })))
        .is_err()
    );
    assert!(
        recorder.families[1]
            .lifecycle
            .get_mut()
            .unwrap()
            .handle
            .is_none()
    );
    assert!(!recorder.shutdown_complete());
    let mut repeated = 0;
    let result = recorder.shutdown_observed(|point| {
        if point == ShutdownPoint::AfterJoin(ObservationFamily::RpiDepth) {
            repeated += 1;
        }
    });
    let reason = result.unwrap_err();
    assert!(reason.starts_with("RpiDepth: exact joined failure"));
    assert_eq!(reason.matches("exact joined failure").count(), 1);
    assert_eq!(repeated, 0);
    assert!(recorder.shutdown_complete());
    assert_eq!(recorder.close_in_place(), Err(reason));
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unwind_after_finalization_does_not_repeat_marker_io() {
    let (mut recorder, root) = fixture("after-marker");
    recorder.mark_accounting_failed(ObservationFamily::ExecutedTrade);
    assert!(
        catch_unwind(AssertUnwindSafe(|| recorder.shutdown_observed(|point| {
            if point == ShutdownPoint::AfterFinalization(ObservationFamily::ExecutedTrade) {
                panic!("controlled post-marker unwind");
            }
        })))
        .is_err()
    );
    let retired = root.with_extension("retired");
    fs::rename(&root, &retired).unwrap();
    assert!(recorder.close_in_place().is_err());
    assert!(recorder.shutdown_complete());
    drop(recorder);
    let recreated = root.exists();
    if recreated {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::remove_dir_all(retired).unwrap();
    assert!(
        !recreated,
        "resuming after the marker recreated a finalized family"
    );
}

struct CountDrop(std::sync::Arc<AtomicU64>);
impl Drop for CountDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

#[test]
fn opaque_native_panic_stays_owned_across_post_join_unwind_until_actor_disposal() {
    let (mut recorder, root) = fixture("retained-panic");
    let drops = std::sync::Arc::new(AtomicU64::new(0));
    let payload = CountDrop(drops.clone());
    recorder.families[1].lifecycle.get_mut().unwrap().handle =
        Some(thread::spawn(move || std::panic::panic_any(payload)));
    assert!(
        catch_unwind(AssertUnwindSafe(|| recorder.shutdown_observed(|point| {
            if point == ShutdownPoint::AfterJoin(ObservationFamily::RpiDepth) {
                panic!("controlled pre-disposal unwind");
            }
        })))
        .is_err()
    );
    assert_eq!(
        drops.load(Ordering::Acquire),
        0,
        "join payload escaped retained ownership during unwind"
    );
    let reason = recorder.close_in_place().unwrap_err();
    assert!(reason.starts_with("RpiDepth: worker panicked"));
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert!(recorder.shutdown_complete());
    assert_eq!(recorder.close_in_place(), Err(reason));
    assert_eq!(drops.load(Ordering::Acquire), 1);
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn disposal_panic_retains_its_secondary_once_and_still_joins_other_workers() {
    struct DisposalPanic {
        calls: std::sync::Arc<AtomicU64>,
        secondary: std::sync::Arc<AtomicU64>,
    }
    impl Drop for DisposalPanic {
        fn drop(&mut self) {
            self.calls.fetch_add(1, Ordering::Release);
            std::panic::panic_any(CountDrop(self.secondary.clone()));
        }
    }
    let (mut recorder, root) = fixture("disposal-panic");
    let calls = std::sync::Arc::new(AtomicU64::new(0));
    let secondary = std::sync::Arc::new(AtomicU64::new(0));
    let payload = DisposalPanic {
        calls: calls.clone(),
        secondary: secondary.clone(),
    };
    recorder.families[1].lifecycle.get_mut().unwrap().handle =
        Some(thread::spawn(move || std::panic::panic_any(payload)));
    recorder.families[2].lifecycle.get_mut().unwrap().handle = Some(thread::spawn(|| Ok(())));
    let mut healthy_joined = 0;
    let result = recorder.shutdown_observed(|point| {
        if point == ShutdownPoint::AfterJoin(ObservationFamily::ReferencePrice) {
            healthy_joined += 1;
        }
    });
    let reason = result.unwrap_err();
    assert!(reason.starts_with("RpiDepth: worker panicked"));
    assert!(reason.contains("worker panic disposal failed"));
    assert_eq!(healthy_joined, 1);
    assert!(
        recorder.families.iter_mut().all(|family| family
            .lifecycle
            .get_mut()
            .unwrap()
            .handle
            .is_none())
    );
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(secondary.load(Ordering::Acquire), 0);
    assert!(
        !recorder.shutdown_complete(),
        "unproven disposal cannot authorize recovery completion"
    );
    assert_eq!(recorder.close_in_place(), Err(reason));
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(secondary.load(Ordering::Acquire), 0);
    // Dispose the controlled secondary only in the test, outside shutdown.
    let retained = recorder.shutdown_progress.families[1].panic.take().unwrap();
    drop(ManuallyDrop::into_inner(retained).into_inner().unwrap());
    assert_eq!(secondary.load(Ordering::Acquire), 1);
    assert!(!recorder.shutdown_complete());
    drop(recorder);
    fs::remove_dir_all(root).unwrap();
}
