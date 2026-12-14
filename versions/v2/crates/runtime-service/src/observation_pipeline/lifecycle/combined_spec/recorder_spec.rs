//! Runtime capture transition; accepted forced-process-crash mechanics stay reused.
use super::{inputs::input, ownership::until};
use crate::observation_pipeline::{
    linked_recorder_supervisor::LinkedRecorderSupervisor,
    open_interest_audit::{CaptureBinding, CaptureBindingAuthority},
};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};
use v2_market_dataset::{BaseCaptureRunId, ObservationAdmission, read_observation_family};
use v2_market_observation::ObservationFamily as F;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
struct Cleanup {
    supervisor: LinkedRecorderSupervisor,
    root: PathBuf,
    authority: CaptureBindingAuthority,
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.supervisor.stop_and_join(Duration::from_secs(4));
        if self.supervisor.is_finished()
            && self.supervisor.recovery_complete()
            && self.authority.is_quiescent()
            && self.root.exists()
        {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
fn exercise(failed_original: bool) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.companion_recording_enabled = true;
    c.dataset_policy.queue_capacity = 4;
    c.dataset_policy.segment_rows = 2;
    c.dataset_policy.retention_segments = 4;
    let settings = SettingsPort::new().apply(c).unwrap();
    let root = super::ownership::root("recorder");
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = "original-a".into();
    let base = Arc::new(RwLock::new(status));
    let authority = CaptureBindingAuthority::default();
    let guard = Cleanup {
        supervisor: LinkedRecorderSupervisor::start(
            Some(root.clone()),
            settings.clone(),
            Some(base.clone()),
            authority.clone(),
        ),
        root,
        authority: authority.clone(),
    };
    let bind = |name: &str| -> CaptureBinding {
        let mut retained = CaptureBinding::unbound();
        until("bound original capture", || {
            retained = authority.bind_exact(name);
            retained.id().is_some()
        });
        retained
    };
    until("original A publication acknowledged", || {
        guard.supervisor.try_snapshot().is_some_and(|s|s.state==crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::Ready && s.recorder.as_ref().is_some_and(|r|r.base_capture_run_id().as_str()=="original-a"))
    });
    let original = bind("original-a");
    assert_eq!(
        original
            .recorder()
            .unwrap()
            .try_record(input(&settings, F::ExecutedTrade, 1), settings.clone()),
        ObservationAdmission::Accepted
    );
    if failed_original {
        original.note_accounting_failed(F::ExecutedTrade);
    }
    base.write().unwrap().capture_run_id = "replacement-b".into();
    until(
        "coherent original retirement acknowledged while A lease is held",
        || {
            guard.supervisor.try_snapshot().is_some_and(|s|s.recorder.is_none() && matches!(s.state,crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::BaseCaptureUnavailable|crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::RecorderUnavailable))
        },
    );
    let mut acknowledgement = None;
    until(
        "retirement controller acknowledges blocked held lease",
        || {
            let Some(mut control) = authority.try_retirement_control() else {
                return false;
            };
            let observed = control.poll();
            let ready = observed.unwrap_or_else(|failure| failure.ready);
            assert!(!ready, "held A lease must block actual retirement");
            let mut handoff = None;
            assert!(!control.take_completed(&mut handoff));
            assert!(handoff.is_none());
            acknowledgement = Some(observed);
            true
        },
    );
    assert_eq!(
        acknowledgement.unwrap().is_err(),
        failed_original,
        "failure and readiness are independent"
    );
    assert!(
        authority.bind_exact("replacement-b").id().is_none(),
        "replacement published while original producer still owns its epoch"
    );
    assert!(!guard.supervisor.is_finished());
    drop(original);
    let replacement = bind("replacement-b");
    assert_eq!(
        replacement
            .recorder()
            .unwrap()
            .try_record(input(&settings, F::ExecutedTrade, 2), settings.clone()),
        ObservationAdmission::Accepted
    );
    drop(replacement);
    let result = guard.supervisor.stop_and_join(Duration::from_secs(4));
    assert!(
        guard.supervisor.is_finished()
            && guard.supervisor.recovery_complete()
            && authority.is_quiescent()
    );
    assert_eq!(
        result.is_err(),
        failed_original,
        "original epoch failure must remain in final native result"
    );
    if failed_original {
        let reason = result.unwrap_err();
        assert!(
            reason.contains("retirement failed") || reason.contains("original-a"),
            "failure lost original attribution: {reason}"
        );
    }
    let read = |name: &str| {
        read_observation_family(
            &guard.root,
            &BaseCaptureRunId::new(name).unwrap(),
            settings.revision(),
            settings.fingerprint(),
            F::ExecutedTrade,
        )
        .unwrap()
    };
    let a = read("original-a");
    let b = read("replacement-b");
    assert_eq!(a.incomplete.is_some(), failed_original);
    assert!(b.incomplete.is_none());
    assert_eq!(b.records.len(), 1);
    assert_eq!(b.records[0].observation.header.sample.provider_sequence, 2);
    assert_eq!(
        b.base_capture_run_id.as_ref().unwrap().as_str(),
        "replacement-b"
    );
    if !failed_original {
        assert_eq!(a.records.len(), 1);
        assert_eq!(a.records[0].observation.header.sample.provider_sequence, 1);
    }
    println!(
        "RECORDER_TRANSITION held_a_blocks_b=true native_join=true original_failed={failed_original} b_rows=1 attribution_separate=true"
    );
}
#[test]
fn capture_rotation_waits_for_actual_original_lease_then_restarts_with_separate_rows() {
    exercise(false);
}
#[test]
fn injected_original_accounting_failure_is_not_relabelled_as_replacement_failure() {
    exercise(true);
}
