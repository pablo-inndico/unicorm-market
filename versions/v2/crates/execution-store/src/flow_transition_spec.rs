#![cfg(test)]
//! Slot, ledger and watermark recovery under replay and write faults.
use super::*;

#[test]
fn two_watermarks_reject_old_replays_with_a_new_position_open() {
    use crate::FlowSink;
    use v2_entry_flow::FlowRecord;
    let keys = settings();
    let scratch = Scratch::new("watermarks");
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    log.acquire("btc", T0).unwrap();
    let first = open_position(&keys);
    let open = |at_us| opening(&keys, at_us);
    for n in 0..64 {
        let at = T0 + n * 2_000_000;
        let state = OpenState {
            opened_at_us: at,
            last_seen_us: at,
            ..first
        };
        log.transition("btc", Some(&open(at)), Some(&state))
            .unwrap();
        if n < 63 {
            let report = crate::flow_ledger_spec::stopped(&keys, at);
            log.transition("btc", Some(&FlowRecord::Trade(Box::new(report))), None)
                .unwrap();
        }
    }
    let last = log.open_position().unwrap().unwrap();
    log.transition("btc", Some(&open(T0)), Some(&first))
        .unwrap();
    let stale = FlowRecord::Trade(Box::new(crate::flow_ledger_spec::stopped(&keys, T0)));
    log.transition("btc", Some(&stale), None).unwrap();
    assert!(log.transition("btc", None, Some(&first)).is_err());
    assert_eq!(log.open_position().unwrap(), Some(last));
    assert_eq!(log.rows().unwrap().len(), 127);
    let db = rusqlite::Connection::open(&scratch.0).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM shadow_transition", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn foreign_open_or_failed_slot_insert_cannot_leave_a_committed_candidate() {
    use crate::FlowSink;
    let keys = settings();
    let scratch = Scratch::new("atomic-open");
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    log.acquire("btc", T0).unwrap();
    let state = open_position(&keys);
    assert!(
        log.transition("btc", Some(&candidate(Verdict::Opened)), Some(&state))
            .is_err()
    );
    let db = rusqlite::Connection::open(&scratch.0).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON execution_open_position BEGIN SELECT RAISE(ABORT, 'fault'); END;").unwrap();
    let open = opening(&keys, T0);
    assert!(log.transition("btc", Some(&open), Some(&state)).is_err());
    assert!(log.rows().unwrap().is_empty());
    assert!(log.open_position().unwrap().is_none());
    db.execute("DROP TRIGGER fail", []).unwrap();
    log.transition("btc", Some(&open), Some(&state)).unwrap();
    log.transition("btc", Some(&open), Some(&state)).unwrap();
    assert_eq!(log.rows().unwrap().len(), 1);
    assert_eq!(log.open_position().unwrap(), Some(state));
}

#[test]
fn missing_committed_slot_or_ledger_cannot_start_a_fresh_session() {
    use crate::FlowSink;
    for close in [false, true] {
        let keys = settings();
        let scratch = Scratch::new(if close {
            "missing-ledger"
        } else {
            "missing-slot"
        });
        let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
        log.acquire("btc", T0).unwrap();
        log.transition(
            "btc",
            Some(&opening(&keys, T0)),
            Some(&open_position(&keys)),
        )
        .unwrap();
        let db = rusqlite::Connection::open(&scratch.0).unwrap();
        if close {
            let event = v2_entry_flow::FlowRecord::Trade(Box::new(
                crate::flow_ledger_spec::stopped(&keys, T0),
            ));
            log.transition("btc", Some(&event), None).unwrap();
            db.execute("DELETE FROM entry_flow_ledger", []).unwrap();
        } else {
            db.execute("DELETE FROM execution_open_position", [])
                .unwrap();
        }
        log.lease(false).unwrap();
        // The opening has aged out but the close still belongs to the ledger window.
        let now = T0 + v2_entry_flow::LEDGER_WINDOW_US + 500_000;
        assert!(log.acquire("btc", now).is_err());
    }
}

#[test]
fn unreadable_ledger_rolls_back_acquisition_without_erasing_evidence() {
    use crate::FlowSink;
    let keys = settings();
    let scratch = Scratch::new("unreadable-ledger");
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    log.claim_scope("btc").unwrap();
    let db = rusqlite::Connection::open(&scratch.0).unwrap();
    db.execute(
        "INSERT INTO entry_flow_ledger(closed_at_us,record) VALUES(?1,x'ff')",
        [T0 as i64],
    )
    .unwrap();
    assert!(log.acquire("btc", T0).is_err());
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM shadow_writer", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(log.ledger(T0).is_err());
}

#[test]
fn a_losing_connection_cannot_release_or_transition_under_the_winners_lease() {
    use crate::FlowSink;
    let keys = settings();
    let scratch = Scratch::new("competing-writers");
    let mut first = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let mut second = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    first.acquire("btc", T0).unwrap();
    assert!(second.acquire("btc", T0).is_err());
    assert!(second.lease(false).is_err());
    assert!(
        second
            .transition(
                "btc",
                Some(&opening(&keys, T0)),
                Some(&open_position(&keys))
            )
            .is_err()
    );
    assert!(first.rows().unwrap().is_empty());
    assert!(second.acquire("btc", T0).is_err());
    first.lease(false).unwrap();
    second.acquire("btc", T0).unwrap();
}
