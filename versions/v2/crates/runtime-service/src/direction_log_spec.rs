//! Published records reach the named file; nothing is written without one.
use v2_direction_store::SqliteDirectionLog;
use v2_runtime_core::EvidenceSnapshot;

use super::{DirectionLog, LogCounts, keep};
use crate::direction_owner::DirectionOwner;
use crate::direction_owner::spec::{depth, market, operation};

/// Publishes one record per second for `seconds` and lets the owner go.
fn publish(path: Option<&std::path::Path>, seconds: u64) -> DirectionLog {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let log = keep(reader, path).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    for second in 0..seconds {
        let after_us = second * 1_000_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    log
}

#[test]
fn published_records_are_written_to_the_named_file_and_read_back_from_it() {
    let name = format!("v2-direction-log-spec-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    let counts = publish(Some(&path), 6).finish();
    let expected = LogCounts {
        published: 6,
        dropped: 0,
        written: 6,
        failed: 0,
    };
    assert_eq!(counts, expected);
    let connection = rusqlite_open(&path);
    let records = connection.records().unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(records.len(), 6);
    assert!(
        records
            .windows(2)
            .all(|pair| pair[1].instant_us - pair[0].instant_us == 1_000_000)
    );
    assert_eq!(records[5].pieces.len(), 32);
    assert_eq!(records[0].reference_price, Some(100.0));
}

fn rusqlite_open(path: &std::path::Path) -> SqliteDirectionLog {
    SqliteDirectionLog::open(path).unwrap()
}

#[test]
fn without_a_named_file_the_records_are_only_held() {
    let log = publish(None, 3);
    assert!(matches!(log, DirectionLog::Held(_)));
    let expected = LogCounts {
        published: 3,
        dropped: 0,
        written: 0,
        failed: 0,
    };
    assert_eq!(log.finish(), expected);
}
