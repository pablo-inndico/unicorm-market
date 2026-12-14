#![cfg(test)]
use super::*;

/// Pure admission metadata for direct real-File/session component controls.
/// This does not authenticate an actual export actor's route or native custody.
pub(super) fn component_control(
    settings: SharedSettingsSnapshot,
    capture: &BaseCaptureRunId,
    parent: Arc<AtomicBool>,
) -> (
    Arc<Control>,
    Arc<std::sync::RwLock<DatasetRecorderStatus>>,
    Arc<Intent>,
) {
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = capture.as_str().to_owned();
    let base = Arc::new(std::sync::RwLock::new(status));
    let (receipt, _publisher) = JoinReceipt::pair();
    let control = Control::new(settings, Some(base.clone()), receipt, 128);
    control.initialized(&Arc::new(AtomicBool::new(true)));
    control.ready(capture);
    let intent = {
        let mut state = control.state.lock().unwrap();
        let intent = state.desired.clone().unwrap();
        state.active = Some(Light {
            serial: intent.serial,
            parent,
        });
        state.status.phase = Phase::Streaming;
        intent
    };
    control.active.store(true, Ordering::Release);
    (control, base, intent)
}

fn metadata_fixture() -> (Arc<Control>, Arc<std::sync::RwLock<DatasetRecorderStatus>>) {
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = "capture-a".into();
    let base = Arc::new(std::sync::RwLock::new(status));
    let (receipt, _publisher) = JoinReceipt::pair();
    let c = Control::new(settings, Some(base.clone()), receipt, 128);
    // Pure protocol fixture only; actual native authority is tested separately.
    c.initialized(&Arc::new(AtomicBool::new(true)));
    (c, base)
}

fn unbound_control() -> (Arc<Control>, Arc<AtomicBool>) {
    let (template, base) = metadata_fixture();
    let (receipt, _publisher) = JoinReceipt::pair();
    (
        Control::new(template.settings().clone(), Some(base), receipt, 128),
        Arc::new(AtomicBool::new(true)),
    )
}

#[test]
fn child_liveness_uses_bound_flag_without_metadata_lock_or_generation_change() {
    let (control, _base) = metadata_fixture();
    control.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    let child = control.child.get().unwrap().clone();
    let generation = control.cancel.generation();
    child.store(false, Ordering::Release);
    let held = control.state.lock().unwrap();
    let live = control.is_live();
    drop(held);
    let attempted = std::cell::Cell::new(false);
    control.capture(Arc::new(AtomicBool::new(true)), |_| {
        attempted.set(true);
        Ok(None)
    });
    assert_eq!(
        control.cancel.generation(),
        generation,
        "test did not isolate the real child signal"
    );
    assert!(
        !live,
        "bound stopped child remains live until unrelated export teardown"
    );
    assert!(!attempted.get(), "stopped child admitted another capture");
}

#[test]
fn child_liveness_stop_before_or_after_init_cannot_be_revived() {
    for before in [true, false] {
        let (control, child) = unbound_control();
        assert!(!control.is_live());
        if !before {
            control.initialized(&child);
            assert!(control.is_live());
            let generation = control.cancel.generation();
            control.initialized(&child);
            assert!(control.is_live());
            assert_eq!(control.cancel.generation(), generation);
        }
        control.stop();
        control.initialized(&child);
        assert!(
            !control.is_live(),
            "late/same-Arc initialization revived stop; before={before}"
        );
        assert!(
            child.load(Ordering::Acquire),
            "export stop wrote the root-owned flag"
        );
        assert!(Arc::ptr_eq(control.child.get().unwrap(), &child));
    }
}

#[test]
fn child_liveness_rejects_different_binding_without_releasing_claim() {
    let (control, _base) = metadata_fixture();
    let original = control.child.get().unwrap().clone();
    active_protocol_claim(&control);
    let replacement = Arc::new(AtomicBool::new(true));
    control.initialized(&replacement);
    assert!(
        !control.is_live(),
        "different child allocation rebound a live control"
    );
    assert!(control.uncertain.load(Ordering::Acquire));
    assert!(
        control.has_ownership(),
        "binding mismatch fabricated teardown"
    );
    assert!(Arc::ptr_eq(control.child.get().unwrap(), &original));
    assert!(original.load(Ordering::Acquire) && replacement.load(Ordering::Acquire));
}

#[test]
fn child_liveness_stopped_initial_flag_never_reopens_same_control() {
    let (control, child) = unbound_control();
    child.store(false, Ordering::Release);
    let worker = Worker::new(control.clone());
    worker.initialized(&child);
    assert!(Arc::ptr_eq(control.child.get().unwrap(), &child));
    assert!(!control.is_live());
    // Even an invalid attempt to reuse that stopped role signal cannot revive export.
    child.store(true, Ordering::Release);
    worker.initialized(&child);
    assert!(!control.is_live());
}

#[test]
fn child_liveness_concurrent_initializer_and_stop_preserve_irreversible_authority() {
    for _ in 0..32 {
        let (control, child) = unbound_control();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let (init, role, begin) = (control.clone(), child.clone(), barrier.clone());
        let initializer = std::thread::spawn(move || {
            begin.wait();
            init.initialized(&role);
        });
        barrier.wait();
        control.stop();
        initializer.join().unwrap();
        assert!(!control.is_live());
        control.initialized(&child);
        assert!(!control.is_live());
        assert!(child.load(Ordering::Acquire));
    }
    // Functional atomic-protocol regression only; no native export/campaign credit.
}

#[test]
fn child_liveness_final_read_rejects_stop_even_during_late_initializer_store() {
    let (control, _base) = metadata_fixture();
    let candidate = control.is_live();
    assert!(candidate);
    control.stop();
    // Deterministic atomic schedule: replay the initializer's permitted late
    // store before its own corrective postcheck. No native scheduling claim.
    control.cancel.epoch.alive.store(true, Ordering::SeqCst);
    assert!(
        !control.finish_liveness_read(candidate),
        "reader combined pre-stop authority with a late initializer store"
    );
    control.stop();
}

#[test]
fn child_liveness_final_read_rejects_root_flag_stop_without_export_generation_change() {
    let (control, _base) = metadata_fixture();
    let candidate = control.is_live();
    assert!(candidate);
    let generation = control.cancel.generation();
    control.child.get().unwrap().store(false, Ordering::Release);
    assert!(
        !control.finish_liveness_read(candidate),
        "final read ignored root-owned child stop"
    );
    assert_eq!(control.cancel.generation(), generation);
}
#[test]
fn stale_ready_context_cannot_replace_newer_observed_capture() {
    let (c, base) = metadata_fixture();
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    let serial = c.state.lock().unwrap().desired.as_ref().unwrap().serial;
    {
        let mut state = c.state.lock().unwrap();
        state.active = Some(Light {
            serial,
            parent: Arc::new(AtomicBool::new(true)),
        });
        c.active.store(true, Ordering::Release);
    }
    base.write().unwrap().capture_run_id = "capture-c".into();
    c.observe_parent();
    assert_eq!(
        c.state
            .lock()
            .unwrap()
            .desired
            .as_ref()
            .unwrap()
            .capture
            .as_str(),
        "capture-c"
    );
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    assert_eq!(
        c.state
            .lock()
            .unwrap()
            .desired
            .as_ref()
            .unwrap()
            .capture
            .as_str(),
        "capture-c",
        "stale child context replaced the latest base identity"
    );
    c.released(serial);
}
#[test]
fn cancellation_advances_without_acquiring_metadata_lock() {
    let (c, _base) = metadata_fixture();
    let held = c.state.lock().unwrap();
    let before = c.cancel.generation();
    c.cancel();
    assert!(c.cancel.generation() > before);
    drop(held);
}

#[test]
fn completed_request_cannot_construct_a_second_candidate() {
    let (c, _base) = metadata_fixture();
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    // This is a pure admission-protocol control, not a native completion proof.
    c.state.lock().unwrap().status.phase = Phase::Complete;
    let attempted = std::cell::Cell::new(false);
    c.capture(Arc::new(AtomicBool::new(true)), |_| {
        attempted.set(true);
        Ok(None)
    });
    assert!(
        !attempted.get(),
        "a completed request constructed another candidate under the same identity"
    );
    assert_eq!(c.state.lock().unwrap().status.phase, Phase::Complete);
}

#[test]
fn new_base_identity_rearms_a_completed_request() {
    let (c, base) = metadata_fixture();
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    let old_serial = c.state.lock().unwrap().status.serial;
    c.state.lock().unwrap().status.phase = Phase::Complete;
    base.write().unwrap().capture_run_id = "capture-c".into();
    c.ready(&BaseCaptureRunId::new("capture-c").unwrap());
    let observed = std::cell::RefCell::new(None);
    c.capture(Arc::new(AtomicBool::new(true)), |intent| {
        *observed.borrow_mut() = Some((intent.capture.as_str().to_owned(), intent.serial));
        Ok(None)
    });
    let (capture, serial) = observed
        .into_inner()
        .expect("new capture remained disabled by old completion");
    assert_eq!(capture, "capture-c");
    assert!(serial > old_serial);
}

#[test]
fn maximum_supported_profile_passes_requested_byte_preflight() {
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 8192;
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    let bytes =
        budget::check(&settings, 4096).expect("maximum profile rejected by export preflight");
    assert!(bytes <= budget::LIVE);
    assert!(bytes.checked_mul(2).unwrap() <= budget::HIGH);
    // This checks the requested-byte formula only, not allocator/high-water acceptance.
}

#[test]
fn status_refuses_a_different_settings_allocation_even_when_values_match() {
    let (c, _base) = metadata_fixture();
    let equivalent = Arc::new((**c.settings()).clone());
    assert_eq!(equivalent, *c.settings());
    assert!(!Arc::ptr_eq(&equivalent, c.settings()));
    c.state.lock().unwrap().status.settings = equivalent;
    assert!(
        c.status().is_none(),
        "status exposed a snapshot outside the shared Settings authority"
    );
}

#[cfg(unix)]
#[test]
fn file_injection_is_instance_local_and_returns_refused_ownership() {
    use std::{
        fs::{self, OpenOptions},
        os::fd::AsRawFd,
    };
    let (c, _base) = metadata_fixture();
    let (other, _other_base) = metadata_fixture();
    let root = std::env::temp_dir().join(format!(
        "v2-export-file-route-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    fs::create_dir(&root).unwrap();
    let open = |name| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))
            .unwrap()
    };
    let first = open("first");
    let first_fd = first.as_raw_fd();
    c.install_file_for_test(first).unwrap();
    assert!(other.take_file_for_test().unwrap().is_none());
    let replacement = open("second");
    let replacement_fd = replacement.as_raw_fd();
    let refused = c.install_file_for_test(replacement).unwrap_err();
    assert_eq!(refused.as_raw_fd(), replacement_fd);
    let taken = c.take_file_for_test().unwrap().unwrap();
    assert_eq!(taken.as_raw_fd(), first_fd);
    assert!(c.take_file_for_test().unwrap().is_none());
    // Pure admission fixture: an active claim refuses injection without dropping it.
    c.active.store(true, Ordering::Release);
    let refused_again = c.install_file_for_test(refused).unwrap_err();
    assert_eq!(refused_again.as_raw_fd(), replacement_fd);
    c.active.store(false, Ordering::Release);
    drop(refused_again);
    drop(taken);
    fs::remove_file(root.join("first")).unwrap();
    fs::remove_file(root.join("second")).unwrap();
    fs::remove_dir(root).unwrap();
}

fn active_protocol_claim(c: &Arc<Control>) -> Arc<Intent> {
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    let mut state = c.state.lock().unwrap();
    let intent = state.desired.clone().unwrap();
    state.active = Some(Light {
        serial: intent.serial,
        parent: Arc::new(AtomicBool::new(true)),
    });
    state.status.phase = Phase::Streaming;
    c.active.store(true, Ordering::Release);
    intent
}

#[test]
fn contended_terminal_failure_is_retained_before_active_release() {
    let (c, _base) = metadata_fixture();
    let intent = active_protocol_claim(&c);
    let mut worker = Worker::new(c.clone());
    worker.held = Some(intent.clone());
    let lock = c.state.lock().unwrap();
    worker.reject(intent.serial, "controlled write failure");
    assert!(
        c.has_ownership(),
        "failure metadata refusal fabricated retirement"
    );
    drop(lock);
    let running = AtomicBool::new(true);
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&intent.capture),
        &running,
    );
    let state = c.status().unwrap();
    assert_eq!(
        state.phase,
        Phase::Failed,
        "terminal failure disappeared on metadata contention"
    );
    assert!(state.failure.is_some());
    let retried = std::cell::Cell::new(false);
    c.capture(Arc::new(AtomicBool::new(true)), |_| {
        retried.set(true);
        Ok(None)
    });
    assert!(!retried.get(), "failed intent constructed a second prefix");
    assert!(!c.has_ownership());
}

#[test]
fn superseded_failure_keeps_original_scope_without_failing_latest_request() {
    let (c, base) = metadata_fixture();
    let intent = active_protocol_claim(&c);
    base.write().unwrap().capture_run_id = "capture-c".into();
    c.observe_parent();
    let outcome = Arc::new(TerminalOutcome {
        intent: intent.clone(),
        failure: BoundedFailure::new("original A write failed"),
        quarantined: false,
        fence: None,
        path: None,
    });
    assert!(c.failure(&outcome));
    let state = c.status().unwrap();
    assert_eq!(state.capture.as_deref().unwrap().as_str(), "capture-c");
    assert_eq!(state.phase, Phase::CancelRequested);
    assert!(
        state.failure.is_none(),
        "A's failure was incorrectly attributed to C"
    );
    let terminal = state
        .terminal
        .expect("original A failure was discarded after C became desired");
    assert_eq!(terminal.intent.capture.as_str(), "capture-a");
    assert_eq!(terminal.intent.serial, intent.serial);
    assert!(Arc::ptr_eq(&terminal.intent.settings, c.settings()));
    c.released(intent.serial);
}

#[test]
fn quarantined_first_cause_survives_publication_until_actor_payload_disposal() {
    struct Payload(Arc<AtomicU64>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let (c, _base) = metadata_fixture();
    c.ready(&BaseCaptureRunId::new("capture-a").unwrap());
    let dropped = Arc::new(AtomicU64::new(0));
    c.capture(Arc::new(AtomicBool::new(true)), |_| {
        std::panic::panic_any(Payload(dropped.clone()));
    });
    let mut worker = Worker::new(c.clone());
    let running = AtomicBool::new(true);
    let capture = BaseCaptureRunId::new("capture-a").unwrap();
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&capture),
        &running,
    );
    let held = c.state.lock().unwrap();
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&capture),
        &running,
    );
    assert!(c.has_ownership());
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    drop(held);
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&capture),
        &running,
    );
    let published = c
        .status()
        .unwrap()
        .terminal
        .expect("quarantined outcome was not flushed");
    assert!(published.quarantined);
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    assert!(c.has_ownership());
    let retired = worker.retire(true);
    assert!(
        retired,
        "actor retirement replaced its acknowledged first cause or lost publication"
    );
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(!c.has_ownership());
    assert!(Arc::ptr_eq(
        &published,
        &c.status().unwrap().terminal.unwrap()
    ));
}

#[test]
fn latest_capture_waits_for_original_failure_publication_and_retirement() {
    let (c, base) = metadata_fixture();
    let original = active_protocol_claim(&c);
    let mut worker = Worker::new(c.clone());
    worker.held = Some(original.clone());
    base.write().unwrap().capture_run_id = "capture-c".into();
    let latest = BaseCaptureRunId::new("capture-c").unwrap();
    c.ready(&latest);
    let attempted = std::cell::Cell::new(false);
    c.capture(Arc::new(AtomicBool::new(true)), |_| {
        attempted.set(true);
        Ok(None)
    });
    assert!(!attempted.get(), "C bypassed A's retained claim");
    worker.reject(original.serial, "original scoped failure");
    let held = c.state.lock().unwrap();
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&latest),
        &AtomicBool::new(true),
    );
    assert!(c.has_ownership());
    drop(held);
    worker.tick(
        std::path::Path::new("unused-protocol-root"),
        Some(&latest),
        &AtomicBool::new(true),
    );
    let status = c.status().unwrap();
    assert_eq!(status.phase, Phase::Requested);
    assert_eq!(status.capture.as_deref(), Some(&latest));
    assert!(status.failure.is_none());
    assert_eq!(status.terminal.unwrap().intent.serial, original.serial);
    assert!(!c.has_ownership());
    let observed = std::cell::RefCell::new(None);
    c.capture(Arc::new(AtomicBool::new(true)), |intent| {
        *observed.borrow_mut() = Some(intent.capture.as_str().to_owned());
        Ok(None)
    });
    assert_eq!(observed.into_inner().as_deref(), Some("capture-c"));
}

#[test]
fn terminal_publication_is_idempotent_and_never_overwrites_newer_or_first_cause() {
    let (c, base) = metadata_fixture();
    let first = active_protocol_claim(&c);
    let original = Arc::new(TerminalOutcome {
        intent: first.clone(),
        failure: BoundedFailure::new("first cause"),
        quarantined: false,
        fence: None,
        path: None,
    });
    assert!(c.failure(&original));
    assert!(c.failure(&original));
    let duplicate = Arc::new(TerminalOutcome {
        intent: first.clone(),
        failure: BoundedFailure::new("different cause"),
        quarantined: false,
        fence: None,
        path: None,
    });
    assert!(!c.failure(&duplicate));
    assert!(Arc::ptr_eq(
        &c.status().unwrap().terminal.unwrap(),
        &original
    ));
    c.released(first.serial);
    base.write().unwrap().capture_run_id = "capture-c".into();
    c.ready(&BaseCaptureRunId::new("capture-c").unwrap());
    let latest = c.state.lock().unwrap().desired.clone().unwrap();
    let newer = Arc::new(TerminalOutcome {
        intent: latest,
        failure: BoundedFailure::new("newer cause"),
        quarantined: false,
        fence: None,
        path: None,
    });
    assert!(c.failure(&newer));
    assert!(!c.failure(&original));
    assert!(Arc::ptr_eq(&c.status().unwrap().terminal.unwrap(), &newer));
}
