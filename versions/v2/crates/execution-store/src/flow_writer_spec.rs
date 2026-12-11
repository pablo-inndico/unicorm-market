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

/// A position opened through the shadow port under the default settings.
fn open_position(keys: &SharedOperationSnapshot) -> OpenState {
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
    let run = |messages: Vec<FlowMessage>| {
        let (publish, taken) = sync_channel(16);
        let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
        let writer = spawn(taken, log).unwrap();
        let sent = messages.len() as u64;
        for message in messages {
            publish.try_send(message).unwrap();
        }
        drop(publish);
        let counters = writer.join();
        assert_eq!(counters.written.load(Ordering::Acquire), sent);
        assert_eq!(counters.failed.load(Ordering::Acquire), 0);
    };
    run(vec![
        FlowMessage::Record(candidate(Verdict::Opened)),
        FlowMessage::Position(Some(position)),
    ]);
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
    run(vec![FlowMessage::Position(None)]);
    let log = SqliteFlowLog::open(&scratch.0, keys.fingerprint()).unwrap();
    assert_eq!(log.open_position().unwrap(), None);
    let flow = start(keys.clone(), T0 + 9_000_000, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    assert!(!flow.port().has_open_position());
}
