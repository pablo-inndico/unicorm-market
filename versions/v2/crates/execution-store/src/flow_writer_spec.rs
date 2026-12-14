#![cfg(test)]
//! The writer keeps what the chain published, and the open position
//! survives the process: kept when it opens, resumed on the next start,
//! emptied when it closes.
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;

use v2_entry_flow::{LedgerStart, Verdict, session_terms, start};
use v2_execution_port::{Answer, ExecutionPort, Offer, ShadowExecution};
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, NetUtilityInput, PlanFigures, TradeSide,
};
use v2_risk_simulation::{EntryPolicy, EntryView, OpenState, Session, UtilitySource};

use crate::flow_log_spec::candidate;
use crate::{FlowMessage, SqliteFlowLog, spawn};

const T0: u64 = 20_796 * 86_400_000_000;

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.03 }
    }
}

struct Utility;
impl UtilitySource for Utility {
    fn net_utility(&self, _figures: &PlanFigures) -> Option<NetUtilityInput> {
        Some(NetUtilityInput {
            expected_bps: 3.0,
            uncertainty_bps: 1.0,
        })
    }
}

fn settings() -> SharedOperationSnapshot {
    let text = "direction.mode = measure\nexecution.mode = shadow";
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

fn opening(keys: &SharedOperationSnapshot, at: u64) -> v2_entry_flow::FlowRecord {
    let v2_entry_flow::FlowRecord::Candidate(mut c) = candidate(Verdict::Opened) else {
        unreachable!()
    };
    c.at_us = at;
    c.settings_fingerprint = keys.fingerprint();
    v2_entry_flow::FlowRecord::Candidate(c)
}

/// A position opened through the shadow port under the default settings.
pub(crate) fn open_position(keys: &SharedOperationSnapshot) -> OpenState {
    let mut terms = session_terms(&keys.execution);
    (terms.target_distance_bps, terms.stop_distance_bps) = (30.0, 16.0);
    let mut port = ShadowExecution::new(Session::new(terms, T0));
    let view = EntryView {
        side: TradeSide::Short,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &Fixed,
    };
    let offer = Offer {
        name: "fusion",
        now_us: T0,
        view: &view,
        utility: &Utility,
        policy: &EntryPolicy::REFERENCE,
        terms,
    };
    assert_eq!(port.open_under(&offer), Ok(Answer::Opened));
    port.open_position().unwrap()
}

/// A file of this test alone, removed before and after.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("v2-entry-flow-{}-{name}.sqlite", std::process::id());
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

#[test]
fn an_open_position_is_kept_resumed_on_the_next_start_and_emptied_when_it_closes() {
    let (keys, scratch) = (settings(), Scratch::new("resume"));
    let position = open_position(&keys);
    let run = |record, state| {
        let (publish, taken) = sync_channel(16);
        let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
        let writer = spawn(taken, log).unwrap();
        let (reply, receive) = sync_channel(1);
        publish
            .send(FlowMessage::Bind("btc".into(), T0, reply))
            .unwrap();
        assert!(receive.recv().unwrap().is_ok());
        let (ack, committed) = sync_channel(1);
        publish
            .send(FlowMessage::Transition {
                scope: "btc".into(),
                record: Some(record),
                position: state,
                ack,
            })
            .unwrap();
        assert!(committed.recv().unwrap());
        publish.send(FlowMessage::Finish).unwrap();
        drop(publish);
        let counters = writer.join();
        assert_eq!(counters.written.load(Ordering::Acquire), 3);
        assert_eq!(counters.failed.load(Ordering::Acquire), 0);
    };
    run(opening(&keys, T0), Some(position));
    // The next process finds the position and continues it.
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let kept = log.open_position().unwrap();
    assert_eq!(kept, Some(position));
    assert_eq!(log.rows().unwrap().len(), 1);
    let flow = start(
        keys.clone(),
        T0 + 5_000_000,
        kept.as_ref(),
        &LedgerStart::fresh(),
    )
    .unwrap()
    .unwrap();
    assert!(flow.port().has_open_position());
    assert_eq!(flow.port().open_position().unwrap().opened_at_us, T0);
    drop(log);
    // Once it closes the slot is empty and a start resumes nothing.
    run(
        v2_entry_flow::FlowRecord::Trade(Box::new(crate::flow_ledger_spec::stopped(&keys, T0))),
        None,
    );
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    assert_eq!(log.open_position().unwrap(), None);
    let flow = start(keys.clone(), T0 + 9_000_000, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    assert!(!flow.port().has_open_position());
}

#[test]
fn replayed_heartbeat_cannot_regress_or_resurrect_a_closed_slot() {
    use crate::FlowSink;
    let (keys, scratch) = (settings(), Scratch::new("stale-heartbeat"));
    let mut log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    log.acquire("btc", T0).unwrap();
    let state = open_position(&keys);
    let opening = opening(&keys, T0);
    log.transition("btc", Some(&opening), Some(&state)).unwrap();
    let later = OpenState {
        last_seen_us: T0 + 10,
        ..state
    };
    log.transition("btc", None, Some(&later)).unwrap();
    let _ = log.transition("btc", None, Some(&state));
    assert_eq!(log.open_position().unwrap(), Some(later));
    let close =
        v2_entry_flow::FlowRecord::Trade(Box::new(crate::flow_ledger_spec::stopped(&keys, T0)));
    log.transition("btc", Some(&close), None).unwrap();
    let _ = log.transition("btc", None, Some(&later));
    log.transition("btc", Some(&opening), Some(&state)).unwrap();
    assert_eq!(log.open_position().unwrap(), None);
    assert_eq!(log.rows().unwrap().len(), 2);
}

#[test]
fn unsuccessful_bind_cannot_claim_scope_or_write_to_a_foreign_run() {
    let (keys, scratch) = (settings(), Scratch::new("failed-bind"));
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    let db = rusqlite::Connection::open(&scratch.0).unwrap();
    db.execute("INSERT INTO shadow_writer VALUES(1)", [])
        .unwrap();
    let (publish, taken) = sync_channel(8);
    let writer = spawn(taken, log).unwrap();
    let (reply, receive) = sync_channel(1);
    publish
        .send(FlowMessage::Bind("btc".into(), T0, reply))
        .unwrap();
    assert!(receive.recv().unwrap().is_err());
    publish
        .send(FlowMessage::Record(candidate(Verdict::NoBarriers)))
        .unwrap();
    publish.send(FlowMessage::Finish).unwrap();
    drop(publish);
    writer.join();
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    assert!(log.rows().unwrap().is_empty());
    let count = |table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!(count("entry_flow_scope"), 0);
    assert_eq!(count("shadow_writer"), 1);
}

#[test]
fn lost_producer_before_or_after_close_keeps_dirty_authority_and_exact_durable_facts() {
    for commit in [false, true] {
        let keys = settings();
        let scratch = Scratch::new(if commit {
            "after-commit"
        } else {
            "before-commit"
        });
        let open = open_position(&keys);
        let (publish, taken) = sync_channel(4);
        let writer = spawn(
            taken,
            SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap(),
        )
        .unwrap();
        let (reply, recv) = sync_channel(1);
        publish
            .send(FlowMessage::Bind("btc".into(), T0, reply))
            .unwrap();
        assert_eq!(recv.recv().unwrap().unwrap().0, None);
        let submit = |event, pos| {
            let (ack, recv) = sync_channel(1);
            publish
                .send(FlowMessage::Transition {
                    scope: "btc".into(),
                    record: Some(event),
                    position: pos,
                    ack,
                })
                .unwrap();
            recv.recv().unwrap()
        };
        assert!(submit(opening(&keys, T0), Some(open)));
        if !commit {
            let db = rusqlite::Connection::open(&scratch.0).unwrap();
            db.execute_batch("CREATE TRIGGER fail BEFORE DELETE ON execution_open_position BEGIN SELECT RAISE(ABORT, 'fault'); END;").unwrap();
        }
        let report = crate::flow_ledger_spec::stopped(&keys, T0);
        let event = v2_entry_flow::FlowRecord::Trade(Box::new(report));
        if commit {
            // The writer commits even though its acknowledgement can no longer be read.
            let (ack, reply) = sync_channel(1);
            drop(reply);
            publish
                .send(FlowMessage::Transition {
                    scope: "btc".into(),
                    record: Some(event),
                    position: None,
                    ack,
                })
                .unwrap();
        } else {
            assert!(!submit(event, None));
            publish.send(FlowMessage::Finish).unwrap();
        }
        drop(publish);
        writer.join();
        let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
        assert_eq!(log.open_position().unwrap(), (!commit).then_some(open));
        assert_eq!(log.rows().unwrap().len(), if commit { 2 } else { 1 });
        let expected = if commit {
            vec![v2_entry_flow::LedgerClose::of(&report)]
        } else {
            vec![]
        };
        assert_eq!(log.ledger(T0).unwrap(), LedgerStart::Restored(expected));
        let (publish, taken) = sync_channel(4);
        let restarted = spawn(taken, log).unwrap();
        let (reply, recv) = sync_channel(1);
        publish
            .send(FlowMessage::Bind("btc".into(), T0, reply))
            .unwrap();
        assert!(recv.recv().unwrap().is_err());
        drop(publish);
        restarted.join();
    }
}

#[path = "flow_transition_spec.rs"]
mod transitions;
