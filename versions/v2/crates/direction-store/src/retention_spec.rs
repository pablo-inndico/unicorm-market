//! Bounded file access, coverage, and reader/writer contention.
use super::*;
use crate::store_spec::record;

#[test]
fn pinned_page_keeps_insert_highwater_and_reports_out_of_order_coverage() {
    let path = std::env::temp_dir().join(format!("qa-pinned-{}.sqlite", std::process::id()));
    let keys = v2_operation_settings::OperationCandidate::parse("")
        .unwrap()
        .accept(1)
        .unwrap();
    let mut writer = SqliteDirectionLog::open_bounded(&path, &keys).unwrap();
    for stamp in [40, 20, 30, 100] {
        writer
            .append_scoped(&record(stamp, None, None), Some("s"))
            .unwrap();
    }
    let reader = SqliteDirectionLog::read_only(&path).unwrap();
    let pinned = reader.pin_report().unwrap();
    let (started, receiving) = std::sync::mpsc::channel();
    let (released, wait_for_release) = std::sync::mpsc::channel();
    let writing = std::thread::spawn(move || {
        writer
            .connection
            .busy_timeout(std::time::Duration::ZERO)
            .unwrap();
        let result = writer.append_scoped(&record(35, None, None), Some("s"));
        assert!(matches!(result, Err(StoreError::Database(e)) if e.contains("locked")));
        started.send(()).unwrap();
        wait_for_release.recv().unwrap();
        writer
            .append_scoped(&record(35, None, None), Some("s"))
            .unwrap();
    });
    receiving.recv().unwrap();
    let page = pinned.report_page("s", u64::MAX - 7, 50, 2).unwrap();
    assert_eq!(page.coverage.high_water_id, 4);
    assert_eq!((page.coverage.first_id, page.coverage.last_id), (1, 3));
    assert_eq!(page.coverage.first_observed_us, Some(30));
    assert_eq!(page.coverage.last_observed_us, Some(40));
    assert!(page.coverage.truncated);
    drop(pinned);
    released.send(()).unwrap();
    writing.join().unwrap();
    let fresh = reader
        .pin_report()
        .unwrap()
        .report_page("s", u64::MAX - 7, 50, 4)
        .unwrap();
    assert_eq!(fresh.coverage.high_water_id, 5);
    assert!(!fresh.coverage.truncated);
    drop(reader);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn late_rows_report_pruning_and_idle_cutoffs_obey_window() {
    let keys = v2_operation_settings::OperationCandidate::parse(
        "retention.window_us = 60000000\nretention.report_rows = 32",
    )
    .unwrap()
    .accept(1)
    .unwrap();
    let mut store = SqliteDirectionLog::new(Connection::open_in_memory().unwrap()).unwrap();
    store.bound(&keys).unwrap();
    for t in (100..=140).chain([1]) {
        store
            .append_scoped(&record(t * 1_000_000, None, None), Some("s"))
            .unwrap();
    }
    let pinned = store.pin_report().unwrap();
    let page = pinned
        .report_page("s", u64::MAX - 7, 140_000_000, usize::MAX)
        .unwrap();
    assert_eq!(page.rows.len(), 32);
    assert_eq!(page.coverage.high_water_id, 42);
    assert_eq!(page.coverage.last_id, 41);
    assert!(page.coverage.truncated);
    let idle = pinned
        .report_page("s", u64::MAX - 7, 210_000_000, 64)
        .unwrap();
    assert!(idle.rows.is_empty());
    assert!(idle.coverage.truncated);
    let before = pinned.report_page("s", u64::MAX - 7, 1, 64).unwrap();
    assert!(!before.coverage.truncated);
}

#[test]
fn reopening_a_bounded_file_preserves_optional_disk_admission() {
    let keys = v2_operation_settings::OperationCandidate::parse("retention.run_bytes = 2097152")
        .unwrap()
        .accept(1)
        .unwrap();
    let folder = std::env::temp_dir().join(format!("qa-reopen-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("direction.sqlite");
    drop(SqliteDirectionLog::open_bounded(&path, &keys).unwrap());
    let mut legacy = SqliteDirectionLog::open(&path).unwrap();
    let service = folder.join("service.log");
    std::fs::File::create(&service)
        .unwrap()
        .set_len(keys.retention.run_bytes / 8 + 1)
        .unwrap();
    assert!(
        legacy
            .append_scoped(&record(1, None, None), Some("s"))
            .is_err()
    );
    assert!(legacy.records().unwrap().is_empty());
    drop(legacy);
    for p in [path, service] {
        std::fs::remove_file(p).unwrap();
    }
    std::fs::remove_dir(folder).unwrap();
}
