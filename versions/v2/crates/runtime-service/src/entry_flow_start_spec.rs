#![cfg(test)]
//! The chain starts only when asked, keeps its records in the named file
//! and resumes the position a previous process left open.
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use v2_entry_flow::{Direction, Instant};
use v2_execution_economics::{BookDepthImpact, BookLevel};
use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_execution_store::{FlowSink, SqliteFlowLog};
use v2_risk_simulation::{EntryView, Session};

use super::*;
use crate::direction_owner::spec::{T0, market, operation};

const BOTH: &str = "direction.mode = measure\nexecution.mode = shadow";

/// A file of one test alone, removed before and after.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("v2-runtime-flow-{}-{name}.sqlite", std::process::id());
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

fn message(result: io::Result<Option<(FlowHost, FlowKeep)>>) -> String {
    result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default()
}

fn bind(host: &mut FlowHost) {
    host.bind_scope("verified-btc".into());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !host.ready() {
        assert!(
            std::time::Instant::now() < until,
            "writer did not confirm scope"
        );
        std::thread::yield_now();
    }
}

#[test]
fn with_either_mode_off_nothing_starts_and_no_file_is_made() {
    let scratch = Scratch::new("off");
    for text in ["", "direction.mode = measure", "execution.mode = shadow"] {
        let started = start_flow(&operation(text), Some(&scratch.0), T0).unwrap();
        assert!(started.is_none(), "{text}");
    }
    assert!(!scratch.0.exists());
    // Real is refused whatever the direction layer does, and shadow
    // without a file to keep its records is refused too.
    for text in [
        "execution.mode = real",
        "direction.mode = measure\nexecution.mode = real",
    ] {
        let refused = start_flow(&operation(text), Some(&scratch.0), T0);
        assert_eq!(message(refused), "real execution disabled");
    }
    let nowhere = start_flow(&operation(BOTH), None, T0);
    assert_eq!(
        message(nowhere),
        "execution.mode = shadow needs V2_ENTRY_FLOW_PATH"
    );
    assert!(!scratch.0.exists());
}

#[test]
fn the_records_are_kept_in_the_file_and_an_open_position_is_resumed() {
    let (scratch, settings) = (Scratch::new("resume"), operation(BOTH));
    let (mut host, keep) = start_flow(&settings, Some(&scratch.0), T0)
        .unwrap()
        .unwrap();
    assert!(!host.has_open_position());
    bind(&mut host);
    let instant = Instant {
        at_us: T0,
        side: Some(Direction::Up),
        ceiling_bps: None,
        floor_bps: None,
        channel: None,
        strength: 0.0,
        settings_fingerprint: 0,
        push: None,
        continues: None,
        picture: v2_direction_host::Picture::default(),
        thesis: None,
    };
    host.decide(&instant, &market(0));
    drop(host);
    let counters = keep.writer.join();
    assert_eq!(counters.written.load(Ordering::Acquire), 4);
    assert_eq!(keep.host.published.load(Ordering::Acquire), 2);
    // A previous process left a position open in the same file.
    let mut log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
    let rows = log.rows().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|row| row.settings_fingerprint == settings.fingerprint())
    );
    let position = {
        let mut terms = v2_entry_flow::session_terms(&settings.execution);
        (terms.target_distance_bps, terms.stop_distance_bps) = (30.0, 16.0);
        let mut port = ShadowExecution::new(Session::new(terms, T0));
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
        port.open_position().unwrap()
    };
    log.position(Some(&position)).unwrap();
    drop(log);
    let (mut host, _keep) = start_flow(&settings, Some(&scratch.0), T0 + 60_000_000)
        .unwrap()
        .unwrap();
    assert!(!host.has_open_position());
    bind(&mut host);
    assert!(host.has_open_position());
}

#[test]
fn the_limit_ledger_of_the_file_is_replayed_and_an_untrusted_one_closes_the_flow() {
    use v2_entry_flow::{FlowRecord, LedgerClose, LedgerRejection, LedgerStart};

    use crate::entry_flow_host::spec::stopped;
    let (scratch, settings) = (Scratch::new("ledger"), operation(BOTH));
    let mut closes = Vec::new();
    {
        let mut log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
        log.claim_scope("verified-btc").unwrap();
        for hour in 1..=3 {
            let report = stopped(&settings, T0 + hour * 3_600_000_000);
            closes.push(LedgerClose::of(&report));
            log.append(&FlowRecord::Trade(Box::new(report))).unwrap();
        }
    }
    let later = T0 + 12 * 3_600_000_000;
    let (_host, keep) = start_flow(&settings, Some(&scratch.0), later)
        .unwrap()
        .unwrap();
    assert_eq!(keep.ledger, LedgerStart::Restored(closes));
    drop((_host, keep));
    // Other settings over the same file: the ledger is not theirs.
    let other = operation(&format!("{BOTH}\nexecution.max_spread_bps = 9.0"));
    let (_host, keep) = start_flow(&other, Some(&scratch.0), later)
        .unwrap()
        .unwrap();
    assert_eq!(
        keep.ledger,
        LedgerStart::Rejected(LedgerRejection::ForeignSettings)
    );
}

#[test]
fn unreadable_shadow_database_leaves_the_service_up_and_the_lane_fenced() {
    let scratch = Scratch::new("unreadable");
    std::fs::write(&scratch.0, b"not a sqlite database").unwrap();
    let (mut host, keep) = start_flow(&operation(BOTH), Some(&scratch.0), T0)
        .unwrap()
        .unwrap();
    host.bind_scope("btc".into());
    assert_eq!(
        keep.ledger,
        v2_entry_flow::LedgerStart::Rejected(v2_entry_flow::LedgerRejection::Corrupt)
    );
    assert!(!host.ready());
    assert!(!host.has_open_position());
}

#[test]
fn restart_under_another_instrument_never_resumes_the_saved_position() {
    let (scratch, settings) = (Scratch::new("foreign-position"), operation(BOTH));
    let state = crate::entry_flow_host::spec::kept(&settings, T0);
    {
        let mut log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
        log.claim_scope("btc").unwrap();
        log.position(Some(&state)).unwrap();
    }
    let (mut host, keep) = start_flow(&settings, Some(&scratch.0), T0 + 60_000_000)
        .unwrap()
        .unwrap();
    host.bind_scope("eth".into());
    assert!(!host.ready());
    host.observe(&market(1));
    assert!(!host.has_open_position());
    drop(host);
    assert_eq!(keep.writer.join().written.load(Ordering::Relaxed), 0);
    let log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
    assert_eq!(log.open_position().unwrap(), Some(state));
    assert!(log.rows().unwrap().is_empty());
}

#[test]
fn legacy_position_without_a_scope_remains_available_for_inspection_only() {
    let (scratch, settings) = (Scratch::new("legacy-position"), operation(BOTH));
    let state = crate::entry_flow_host::spec::kept(&settings, T0);
    let mut log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
    log.position(Some(&state)).unwrap();
    drop(log);
    let (mut host, keep) = start_flow(&settings, Some(&scratch.0), T0 + 60_000_000)
        .unwrap()
        .unwrap();
    host.bind_scope("btc".into());
    assert!(!host.ready());
    assert!(!host.has_open_position());
    drop(host);
    assert_eq!(keep.writer.join().written.load(Ordering::Relaxed), 0);
    assert_eq!(
        SqliteFlowLog::open(&scratch.0, settings.fingerprint())
            .unwrap()
            .open_position()
            .unwrap(),
        Some(state)
    );
}

#[test]
fn restart_uses_the_last_committed_heartbeat_for_the_blind_interval() {
    let (scratch, settings) = (Scratch::new("committed-heartbeat"), operation(BOTH));
    let state = crate::entry_flow_host::spec::kept(&settings, T0);
    let mut log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
    log.claim_scope("verified-btc").unwrap();
    log.position(Some(&state)).unwrap();
    drop(log);
    for second in [31, 75] {
        let (mut host, keep) = start_flow(&settings, Some(&scratch.0), T0 + second * 1_000_000)
            .unwrap()
            .unwrap();
        bind(&mut host);
        assert!(host.has_open_position());
        host.observe(&market(second * 1_000_000));
        // Finish is ordered behind the enqueued heartbeat even if the host has not polled its ack.
        drop(host);
        assert_eq!(keep.writer.join().failed.load(Ordering::Relaxed), 0);
    }
    let log = SqliteFlowLog::open(&scratch.0, settings.fingerprint()).unwrap();
    let resumes: Vec<_> = log
        .rows()
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == "resumed")
        .collect();
    assert_eq!(resumes.len(), 2);
    assert_eq!(
        resumes[1].detail,
        format!("last_seen_us={};blind_us=44000000", T0 + 31_000_000)
    );
    assert_eq!(
        log.open_position().unwrap().unwrap().last_seen_us,
        T0 + 75_000_000
    );
}
