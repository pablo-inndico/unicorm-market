use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn scope() -> Arc<PointCurrency> {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    Arc::new(PointCurrency::new(settings))
}

#[test]
fn successful_data_does_not_increment_gap_and_quality_does_not_admit_data() {
    let scope = scope();
    {
        let write = scope.begin(PointRole::Oi);
        write.observe_epoch(2);
    }
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    assert_eq!(read.role(PointRole::Oi).unwrap().known_epoch, 2);
    assert_eq!(read.role(PointRole::Oi).unwrap().admitted_epoch, 0);
    {
        let write = scope.begin(PointRole::Oi);
        write.commit_data(2);
    }
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    assert_eq!(read.role(PointRole::Oi).unwrap().admitted_epoch, 2);
    assert_eq!(read.role(PointRole::Oi).unwrap().gap_revision, 0);
}

#[test]
fn failed_newer_attempt_keeps_admitted_epoch_and_same_epoch_success_keeps_gap() {
    let scope = scope();
    {
        let write = scope.begin(PointRole::Mark);
        write.observe_epoch(1);
        write.commit_data(1);
    }
    let before = scope.capture_gap(PointRole::Mark).unwrap();
    {
        let write = scope.begin(PointRole::Mark);
        write.observe_epoch(2);
        write.record_gap();
    }
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    let row = read.role(PointRole::Mark).unwrap();
    assert_eq!((row.known_epoch, row.admitted_epoch), (2, 1));
    assert_eq!(row.gap_revision, before + 1);
    let rebound = scope.capture_gap(PointRole::Mark).unwrap();
    {
        let write = scope.begin(PointRole::Mark);
        write.commit_data(2);
    }
    assert_eq!(scope.capture_gap(PointRole::Mark), Some(rebound));
    assert_ne!(
        before, rebound,
        "retained old stamps cannot acquire recovery"
    );
}

#[test]
fn writer_pressure_is_role_local_and_reader_always_runs_once() {
    let scope = scope();
    let writer = scope.begin(PointRole::Mark);
    let (read, value) = PointCurrency::snapshot_with(&scope, || 17);
    assert!(read.role(PointRole::Mark).is_none());
    assert!(read.role(PointRole::Oi).is_some());
    assert_eq!(value, 17);
    drop(writer);
    assert!(
        PointCurrency::snapshot_with(&scope, || ())
            .0
            .role(PointRole::Mark)
            .is_some()
    );
}

#[test]
fn writer_inside_consumer_read_invalidates_only_that_role() {
    let scope = scope();
    let (read, value) = PointCurrency::snapshot_with(&scope, || {
        let write = scope.begin(PointRole::Oi);
        write.observe_epoch(7);
        23
    });
    assert!(read.role(PointRole::Mark).is_some());
    assert!(read.role(PointRole::Oi).is_none());
    assert_eq!(value, 23);
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    assert_eq!(read.role(PointRole::Oi).unwrap().known_epoch, 7);
}

#[test]
fn gap_exhaustion_is_sticky_across_generation_changes() {
    let scope = scope();
    scope.rows[0].gap_revision.store(u64::MAX, Ordering::SeqCst);
    {
        let write = scope.begin(PointRole::Mark);
        write.record_gap();
        write.observe_epoch(9);
        write.commit_data(9);
    }
    assert!(scope.capture_gap(PointRole::Mark).is_none());
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    let row = read.role(PointRole::Mark).unwrap();
    assert!(row.exhausted);
    assert_eq!(row.gap_revision, u64::MAX);
    assert_eq!((row.known_epoch, row.admitted_epoch), (9, 9));
    assert_eq!(scope.capture_gap(PointRole::Oi), Some(0));
}

#[test]
fn writer_unwind_finishes_coherence_without_erasing_the_recorded_gap() {
    let scope = scope();
    let result = std::panic::catch_unwind(|| {
        let write = scope.begin(PointRole::Mark);
        write.record_gap();
        panic!("intentional point writer unwind");
    });
    assert!(result.is_err());
    let (read, ()) = PointCurrency::snapshot_with(&scope, || ());
    assert_eq!(read.role(PointRole::Mark).unwrap().gap_revision, 1);
}
