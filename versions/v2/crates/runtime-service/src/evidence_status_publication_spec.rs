//! Deterministic critical-section proof; no timing thresholds or stress fixture.
use super::*;
use crate::evidence_pipeline_worker::new_publication;
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, RwLock},
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn seed(name: &str) -> DatasetRecorderStatus {
    let mut value = crate::evidence_recorder::empty_recorder_status();
    value.capture_run_id = name.to_owned();
    value.source_revision = 17;
    value.source_fingerprint = 23;
    value.records = 41;
    value.last_error = Some("owned seed".to_owned());
    value
}
#[test]
fn native_collection_does_not_exclude_capture_status_readers() {
    let status = new_publication(Arc::new(RwLock::new(seed("old"))));
    let reader_available = Cell::new(false);
    let next = seed("new");
    publish_collected(&status, None, || {
        reader_available.set(status.try_read().is_ok());
        next
    });
    assert!(
        reader_available.get(),
        "native status collection must run outside the public write lock"
    );
    assert_eq!(status.read().unwrap().capture_run_id, "new");
}
#[test]
fn collector_panic_does_not_poison_the_published_capture() {
    let mut before = seed("survives");
    before.last_error = None;
    before.manifest_complete = true;
    let status = new_publication(Arc::new(RwLock::new(before.clone())));
    let failed = catch_unwind(AssertUnwindSafe(|| {
        publish_collected(&status, None, || panic!("owned collector failure"));
    }));
    let payload = failed.expect_err("collector panic must propagate");
    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("owned collector failure")
    );
    assert!(
        !status.is_poisoned(),
        "collector panic must not poison the public capture status"
    );
    let mut expected = before;
    expected.last_error = Some("native recorder status collection panicked".to_owned());
    expected.manifest_complete = false;
    assert_eq!(
        *status.read().unwrap(),
        expected,
        "collector failure must revoke cached capture authority before unwinding"
    );
}
#[test]
fn collected_snapshot_is_published_exactly_once_without_reducing_fields() {
    let status = new_publication(Arc::new(RwLock::new(seed("old"))));
    let mut next = seed("new");
    next.segments = 7;
    next.incomplete_segments = 2;
    next.manifest_complete = true;
    next.last_segment_bytes = 4096;
    next.active_segment_id = 8;
    next.queue.depth = 3;
    next.queue.drops = 5;
    next.queue.oldest_age_us = 123;
    let calls = Cell::new(0);
    publish_collected(&status, None, || {
        calls.set(calls.get() + 1);
        next.clone()
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(*status.read().unwrap(), next);
}
#[test]
fn absent_recorder_leaves_the_published_snapshot_unchanged() {
    let before = seed("unchanged");
    let status = new_publication(Arc::new(RwLock::new(before.clone())));
    publish_status(&None, &status);
    assert_eq!(*status.read().unwrap(), before);
}
#[test]
fn known_poison_remains_fail_closed_without_collecting() {
    let before = seed("poisoned");
    let status = new_publication(Arc::new(RwLock::new(before.clone())));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _held = status.write().unwrap();
        panic!("owned publication poison");
    }));
    let called = Cell::new(false);
    publish_collected(&status, None, || {
        called.set(true);
        seed("must not publish")
    });
    assert!(!called.get());
    assert_eq!(**status.read().unwrap_err().get_ref(), before);
}
struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
#[test]
fn real_native_recorder_wrapper_copies_exact_status_and_closes_cleanly() {
    let root =
        Root(std::env::temp_dir().join(format!("v2-status-publication-{}", std::process::id())));
    std::fs::create_dir(&root.0).unwrap();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let recorder = Some(AsyncDatasetRecorder::start(settings.clone(), root.0.clone()).unwrap());
    let native = recorder.as_ref().unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &native.settings_snapshot().unwrap(),
        &settings
    ));
    native.flush().unwrap();
    let expected = native.status();
    let status = new_publication(Arc::new(RwLock::new(seed("replaced"))));
    publish_status(&recorder, &status);
    assert_eq!(*status.read().unwrap(), expected);
    let run = root.0.join(&expected.capture_run_id);
    drop(recorder); // Actual native worker join, not a timeout or status inference.
    assert!(run.join("run.complete.json").is_file());
    assert!(!run.join("run.active").exists());
}
