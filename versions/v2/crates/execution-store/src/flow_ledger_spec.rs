#![cfg(test)]
//! The limit ledger survives the process, and one that cannot be trusted
//! is refused with its reason.
use std::path::PathBuf;

use rusqlite::Connection;
use v2_entry_flow::{
    FlowRecord, LEDGER_WINDOW_US, LedgerClose, LedgerRejection, LedgerStart, session, session_terms,
};
use v2_execution_economics::{BookDepthImpact, BookLevel};
use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_risk_contracts::DepthImpact;
use v2_risk_simulation::{EntryView, Session, Tick, TradeReport};

use crate::{FlowSink, SqliteFlowLog};

const T0: u64 = 20_796 * 86_400_000_000;
const HOUR: u64 = 3_600_000_000;

fn settings(text: &str) -> SharedOperationSnapshot {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

/// A position opened at `at_us` and closed by its stop one second later.
pub(crate) fn stopped(keys: &SharedOperationSnapshot, at_us: u64) -> TradeReport {
    let mut terms = session_terms(&keys.execution);
    (terms.target_distance_bps, terms.stop_distance_bps) = (30.0, 16.0);
    let mut port = ShadowExecution::new(Session::new(terms, at_us));
    let levels = [BookLevel {
        price: 100_000.0,
        quantity: 1_000.0,
    }];
    let view = EntryView {
        side: terms.side,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &BookDepthImpact {
            bids: &levels,
            asks: &levels,
        },
    };
    assert!(port.open("fusion", &view).is_ok());
    let tick = |after_us: u64, mark: f64| Tick {
        now_us: at_us + after_us,
        mark: Some(mark),
        observable: true,
        passive_touch: None,
        spread_bps: Some(0.2),
        exit_impact: DepthImpact::Available { quote: 0.03 },
    };
    assert_eq!(port.observe(&tick(500_000, 100_000.0)), Ok(None));
    port.observe(&tick(1_000_000, 99_800.0))
        .unwrap()
        .expect("stopped")
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("v2-flow-ledger-{}-{name}.sqlite", std::process::id());
        let path = std::env::temp_dir().join(file);
        let _ = std::fs::remove_file(&path);
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Keeps three stops of today in the file and returns them.
fn three_stops(scratch: &Scratch, keys: &SharedOperationSnapshot) -> Vec<LedgerClose> {
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let mut closes = Vec::new();
    for hour in 1..=3 {
        let report = stopped(keys, T0 + hour * HOUR);
        closes.push(LedgerClose::of(&report));
        log.append(&FlowRecord::Trade(Box::new(report))).unwrap();
    }
    assert!(
        closes
            .iter()
            .all(|close| close.by_stop && close.net_quote < 0.0)
    );
    closes
}

#[test]
fn a_tripped_breaker_is_still_tripped_after_the_ledger_is_saved_and_loaded() {
    let (scratch, keys) = (Scratch::new("tripped"), settings(""));
    let closes = three_stops(&scratch, &keys);
    // Another process, later the same day.
    let now = T0 + 12 * HOUR;
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let ledger = log.ledger(now).unwrap();
    assert_eq!(ledger, LedgerStart::Restored(closes));
    let mut session = session(&keys, now, &ledger);
    let limits = session.ledger.snapshot(now);
    assert!(limits.restored);
    assert_eq!(limits.day_stops, session.breakers.daily_stop_limit);
    // Past the ledger window nothing is replayed any more.
    let later = log
        .ledger(T0 + 3 * HOUR + LEDGER_WINDOW_US + 2_000_000)
        .unwrap();
    assert_eq!(later, LedgerStart::fresh());
}

#[test]
fn a_ledger_of_other_settings_or_a_corrupt_one_is_rejected_with_its_reason() {
    let (scratch, keys) = (Scratch::new("rejected"), settings(""));
    three_stops(&scratch, &keys);
    let now = T0 + 12 * HOUR;
    let other = settings("execution.max_spread_bps = 9.0");
    let foreign = SqliteFlowLog::open(&scratch.0, other.fingerprint()).unwrap();
    let rejected = LedgerStart::Rejected(LedgerRejection::ForeignSettings);
    assert_eq!(foreign.ledger(now).unwrap(), rejected);
    // The session it gives is not restored: both breakers keep blocking.
    assert!(
        !session(&other, now, &rejected)
            .ledger
            .snapshot(now)
            .restored
    );
    drop(foreign);
    // One digit of one row changed by something else.
    let raw = Connection::open(&scratch.0).unwrap();
    let text: String = raw
        .query_row(
            "SELECT record FROM entry_flow_ledger WHERE id = 2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let forged = text.replacen(" 1 ", " 0 ", 1);
    assert_ne!(forged, text);
    raw.execute(
        "UPDATE entry_flow_ledger SET record = ?1 WHERE id = 2",
        [forged],
    )
    .unwrap();
    drop(raw);
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let corrupt = LedgerStart::Rejected(LedgerRejection::Corrupt);
    assert_eq!(log.ledger(now).unwrap(), corrupt);
}

#[test]
fn durable_close_rolls_back_after_a_failed_slot_write_and_replays_once() {
    let scratch = Scratch::new("atomic-close");
    let keys = settings("");
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    log.acquire("btc", T0).unwrap();
    let report = stopped(&keys, T0);
    let event = FlowRecord::Trade(Box::new(report));
    let db = Connection::open(&scratch.0).unwrap();
    log.position(Some(&crate::flow_writer_spec::open_position(&keys)))
        .unwrap();
    db.execute_batch("CREATE TRIGGER inject BEFORE DELETE ON execution_open_position BEGIN SELECT RAISE(ABORT, 'fault'); END;").unwrap();
    assert!(log.transition("btc", Some(&event), None).is_err());
    assert!(log.rows().unwrap().is_empty());
    assert_eq!(log.ledger(T0).unwrap(), LedgerStart::fresh());
    db.execute("DROP TRIGGER inject", []).unwrap();
    log.transition("btc", Some(&event), None).unwrap();
    log.transition("btc", Some(&event), None).unwrap();
    assert_eq!(log.rows().unwrap().len(), 1);
    assert_eq!(
        log.ledger(T0).unwrap(),
        LedgerStart::Restored(vec![LedgerClose::of(&report)])
    );
    assert!(log.open_position().unwrap().is_none());
}
