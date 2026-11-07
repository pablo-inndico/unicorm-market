use std::{
    fs,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use v2_market_dataset::{BaseCaptureRunId, DatasetRecorderStatus, ObservationRecorderSet};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::{LinkedRecorderState, LinkedRecorderSupervisor};
use crate::observation_pipeline::open_interest_audit::CaptureBindingAuthority;

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    SettingsPort::new().apply(candidate).expect("settings")
}

fn base_status(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    capture: &str,
) -> DatasetRecorderStatus {
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = capture.to_owned();
    status
}

fn wait_for_capture(
    supervisor: &LinkedRecorderSupervisor,
    capture: &str,
) -> super::LinkedRecorderSnapshot {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if let Some(snapshot) = supervisor.try_snapshot()
            && snapshot
                .recorder
                .as_ref()
                .is_some_and(|recorder| recorder.base_capture_run_id().as_str() == capture)
        {
            return snapshot;
        }
        assert!(Instant::now() < deadline, "linked capture did not converge");
        std::thread::yield_now();
    }
}

#[test]
fn state_lock_contention_retains_the_exact_previous_capture() {
    let settings = settings();
    let root = std::env::temp_dir().join(format!("v2-linked-contention-{}", std::process::id()));
    let base = Arc::new(RwLock::new(base_status(&settings, "capture-a")));
    let authority = CaptureBindingAuthority::default();
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings,
        Some(base),
        authority.clone(),
    );
    let mut retained = wait_for_capture(&supervisor, "capture-a");
    let guard = supervisor.state.write().expect("state lock");
    assert!(!supervisor.refresh_snapshot(&mut retained));
    assert_eq!(
        retained
            .recorder
            .as_ref()
            .expect("retained recorder")
            .base_capture_run_id()
            .as_str(),
        "capture-a"
    );
    drop(guard);
    retained.recorder = None;
    supervisor.request_stop();
    assert!(supervisor.stop_and_join(Duration::from_secs(1)).is_ok());
    assert!(authority.is_quiescent());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn base_capture_rotation_retires_a_before_publishing_b_and_shutdown_is_joined() {
    let settings = settings();
    let root = std::env::temp_dir().join(format!("v2-linked-rotation-{}", std::process::id()));
    let base = Arc::new(RwLock::new(base_status(&settings, "capture-a")));
    let authority = CaptureBindingAuthority::default();
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings.clone(),
        Some(Arc::clone(&base)),
        authority.clone(),
    );
    let mut first = wait_for_capture(&supervisor, "capture-a");
    first.recorder = None;
    *base.write().unwrap() = base_status(&settings, "capture-b");
    let mut second = wait_for_capture(&supervisor, "capture-b");
    assert_eq!(second.state, LinkedRecorderState::Ready);
    second.recorder = None;

    supervisor.request_stop();
    assert!(supervisor.stop_and_join(Duration::from_secs(1)).is_ok());
    assert!(authority.is_quiescent());
    let replacement = ObservationRecorderSet::start(
        root.clone(),
        settings,
        BaseCaptureRunId::new("capture-c").unwrap(),
        4,
        2,
    )
    .expect("joined shutdown releases every writer lease");
    replacement.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[path = "finalization_spec.rs"]
mod finalization_spec;

#[path = "recovery_spec.rs"]
mod recovery_spec;
