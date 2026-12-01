//! Actual rejection branches under controlled local locks, without network I/O.
use super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::open_interest_audit::CaptureBindingFailureReason as Reason;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, RwLock};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn status(settings: &SharedSettingsSnapshot) -> CaptureFixture {
    let mut value = crate::evidence_recorder::empty_recorder_status();
    value.source_revision = settings.revision();
    value.source_fingerprint = settings.fingerprint();
    value.capture_run_id = "reason-probe".into();
    CaptureFixture::new(settings, Arc::new(RwLock::new(value)))
}
fn rejected(binding: CaptureBinding, reason: Reason) {
    assert!(binding.id().is_none());
    assert!(binding.recorder().is_none());
    assert_eq!(binding.failure_reason(), Some(reason));
    assert_eq!(binding.clone().failure_reason(), Some(reason));
}

#[test]
fn missing_base_status_has_its_own_reason() {
    rejected(
        capture_binding(&settings(), None, &CaptureBindingAuthority::default()),
        Reason::BaseStatusMissing,
    );
}
#[test]
fn busy_capture_control_remains_nonblocking_and_reports_control_contention() {
    let settings = settings();
    let status = status(&settings);
    let link = status.link();
    let binding = status.with_control_write(|| {
        capture_binding(&settings, Some(&link), &CaptureBindingAuthority::default())
    });
    rejected(binding, Reason::BaseControlContended);
}

#[test]
fn poisoned_base_status_is_distinct_from_contention() {
    let settings = settings();
    let status = status(&settings);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _held = status.write().unwrap();
            panic!("controlled base-status poison");
        }))
        .is_err()
    );
    rejected(
        capture_binding(
            &settings,
            Some(&status.link()),
            &CaptureBindingAuthority::default(),
        ),
        Reason::BaseStatusPoisoned,
    );
}
#[test]
fn every_existing_identity_rejection_stays_rejected() {
    let settings = settings();
    for branch in 0..4 {
        let status = status(&settings);
        status.update(&settings, |value| match branch {
            0 => value.source_revision += 1,
            1 => value.source_fingerprint ^= 1,
            2 => value.capture_run_id.clear(),
            _ => value.last_error = Some("controlled native error".into()),
        });
        rejected(
            capture_binding(
                &settings,
                Some(&status.link()),
                &CaptureBindingAuthority::default(),
            ),
            Reason::BaseControlUnavailable,
        );
    }
}
#[test]
fn valid_base_status_preserves_the_authority_failure() {
    let settings = settings();
    rejected(
        capture_binding(
            &settings,
            Some(&status(&settings).link()),
            &CaptureBindingAuthority::default(),
        ),
        Reason::AuthorityNoEpoch,
    );
}

#[test]
fn poisoned_capture_control_is_distinct_and_close_cannot_reopen_it() {
    let settings = settings();
    let status = status(&settings);
    let link = status.link();
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            status.with_control_write(|| panic!("controlled capture-control poison"));
        }))
        .is_err()
    );
    status.close();
    rejected(
        capture_binding(&settings, Some(&link), &CaptureBindingAuthority::default()),
        Reason::BaseControlPoisoned,
    );
}
