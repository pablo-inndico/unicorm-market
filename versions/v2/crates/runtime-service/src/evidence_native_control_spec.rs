//! Native ownership/rotation proof, with no provider or external socket.
use super::{prepare, publish_status, status_publication::capture_control::RecorderPublication};
use crate::evidence_recorder::empty_recorder_status;
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};
use v2_runtime_core::{MarketEvidenceStage, SettingsCandidate, SettingsPort};

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_prepare_publication_rotation_disable_and_close_keep_exact_authority() {
    let root = Root(std::env::temp_dir().join(format!("v2-native-control-{}", std::process::id())));
    std::fs::create_dir(&root.0).unwrap();
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = true;
    let first = port.apply(candidate.clone()).unwrap();
    let publication = RecorderPublication::new(Arc::new(RwLock::new(empty_recorder_status())));
    let link = publication.link();
    let mut native = publication.own(None);
    let mut stage = MarketEvidenceStage::from_settings(None);
    assert!(prepare(
        &mut stage,
        &mut native,
        &first,
        &root.0,
        &publication
    ));
    publish_status(&native, &publication);
    let capture = native.as_ref().unwrap().status().capture_run_id;
    let first_ready = link.with_ready(&first, |v| {
        Arc::ptr_eq(v.settings, &first) && v.capture_id.as_str() == capture
    }) == Ok(true);
    let foreign = Arc::new((*first).clone());
    let foreign_rejected = link.with_ready(&foreign, |_| ()).is_err();
    let metadata = link.metadata();
    let held = metadata.write().unwrap();
    let ready_under_diagnostic_write = link.with_ready(&first, |_| true) == Ok(true);
    drop(held);

    candidate.leverage += 1.0;
    let next = port.apply(candidate.clone()).unwrap();
    assert!(prepare(
        &mut stage,
        &mut native,
        &next,
        &root.0,
        &publication
    ));
    publish_status(&native, &publication);
    let rotated = link.with_ready(&next, |v| {
        Arc::ptr_eq(v.settings, &next) && v.capture_id.as_str() == capture
    }) == Ok(true);
    let old_rejected = link.with_ready(&first, |_| ()).is_err();

    candidate.dataset_policy.enabled = false;
    let disabled = port.apply(candidate.clone()).unwrap();
    assert!(prepare(
        &mut stage,
        &mut native,
        &disabled,
        &root.0,
        &publication
    ));
    publish_status(&native, &publication);
    let disabled_revoked = native.is_none() && link.with_ready(&next, |_| ()).is_err();
    let first_complete = root.0.join(&capture).join("run.complete.json").is_file();

    candidate.dataset_policy.enabled = true;
    let restarted = port.apply(candidate).unwrap();
    assert!(prepare(
        &mut stage,
        &mut native,
        &restarted,
        &root.0,
        &publication
    ));
    publish_status(&native, &publication);
    let final_capture = native.as_ref().unwrap().status().capture_run_id;
    let reopened = link.with_ready(&restarted, |_| true) == Ok(true);
    drop(native); // Actual native worker joins after control revocation.
    let closed = link.with_ready(&restarted, |_| ()).is_err();
    let final_complete = root
        .0
        .join(final_capture)
        .join("run.complete.json")
        .is_file();
    assert_eq!(
        [
            first_ready,
            foreign_rejected,
            ready_under_diagnostic_write,
            rotated,
            old_rejected,
            disabled_revoked,
            first_complete,
            reopened,
            closed,
            final_complete
        ],
        [true; 10],
        "native prepare/publish/rotation/disable/close authority contract failed"
    );
}
