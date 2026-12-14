//! The measuring side leaves a status file only when asked, and what the
//! owner and the chain see reaches it.
use std::path::PathBuf;
use std::sync::Arc;

use v2_entry_flow::LedgerStart;
use v2_runtime_core::EvidenceSnapshot;

use super::*;
use crate::direction_owner::spec::{T0, depth, market, operation};
use crate::entry_flow_host::FlowHost;
use crate::entry_flow_host::spec::kept;

const BOTH: &str = "direction.mode = measure\nexecution.mode = shadow";

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = format!("v2-measuring-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn clock() -> u64 {
    T0
}

fn status_of(text: &str, scratch: &Scratch) -> Option<String> {
    let paths = Paths {
        direction_log: Some(scratch.0.join("direction.sqlite")),
        entry_flow: Some(scratch.0.join("flow.sqlite")),
        status: Some(scratch.0.join("status.json")),
        warm: None,
    };
    let _ = std::fs::remove_file(paths.status.as_ref().unwrap());
    let (_pipeline, keep) = start_measuring(16, &operation(text), &paths, clock).unwrap();
    keep.status.as_ref()?;
    for _ in 0..400 {
        if let Ok(text) = std::fs::read_to_string(paths.status.as_ref().unwrap()) {
            return Some(text);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no status file");
}

#[test]
fn the_status_file_exists_only_while_the_direction_layer_measures() {
    let scratch = Scratch::new("modes");
    assert_eq!(status_of("", &scratch), None);
    assert_eq!(status_of("execution.mode = shadow", &scratch), None);
    assert!(!scratch.0.join("status.json").exists());
    // Measuring without the chain: the chain is absent, not zero.
    let alone = status_of("direction.mode = measure", &scratch).unwrap();
    assert!(alone.contains("\"chain\":null"), "{alone}");
    let fingerprint = operation(BOTH).fingerprint();
    let both = status_of(BOTH, &scratch).unwrap();
    assert!(
        both.contains(&format!("\"settings_fingerprint\":\"{fingerprint}\"")),
        "{both}"
    );
    assert!(
        both.contains(&format!("\"process_started_us\":{T0},")),
        "{both}"
    );
    assert!(both.contains("\"limit_ledger\":\"restored\""), "{both}");
    assert!(both.contains("\"open_position\":false"), "{both}");
    // No path named: nothing is written, the rest starts as before.
    let alone = operation("direction.mode = measure");
    let (_pipeline, keep) = start_measuring(16, &alone, &Paths::default(), clock).unwrap();
    assert!(keep.status.is_none() && keep.flow.is_none() && keep.direction_log.is_some());
    // The chain without a file to keep its records is refused, as before.
    let refused = start_measuring(16, &operation(BOTH), &Paths::default(), clock);
    assert!(refused.is_err());
}

#[test]
fn what_the_owner_and_the_chain_see_reaches_the_tally() {
    let settings = operation(BOTH);
    let tally = Arc::new(StatusTally::default());
    let state = kept(&settings, T0);
    let ledger = LedgerStart::fresh();
    let (mut host, flow) = FlowHost::start(settings.clone(), T0 + 1, Some(&state), &ledger)
        .unwrap()
        .unwrap();
    host.bind_scope("fixture".into());
    let host = host.with_tally(Arc::clone(&tally));
    assert!(tally.read().open_position);
    let (owner, _reader) = DirectionOwner::start(settings).unwrap();
    let mut owner = owner.with_flow(Some(host)).with_tally(Arc::clone(&tally));
    let evidence = EvidenceSnapshot::unavailable();
    for tenth in 10..1_300 {
        let after_us = tenth * 100_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
        for message in flow.messages.try_iter() {
            if let v2_execution_store::FlowMessage::Transition { ack, .. } = message {
                ack.try_send(true).unwrap();
            }
        }
    }
    let read = tally.read();
    assert_eq!(read.first_event_us, Some(T0 + 1_000_000));
    assert_eq!(read.last_event_us, Some(T0 + 129_900_000));
    assert_eq!(read.last_call, "warming_up_thesis");
    // The clock control at the first instant and at each minute, and the
    // resumed position once.
    assert_eq!(
        (read.flow.candidates, read.flow.resumed, read.uncounted),
        (3, 1, 0)
    );
}
