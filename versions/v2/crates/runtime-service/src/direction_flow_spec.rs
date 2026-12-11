//! The direction owner feeds the simulation chain, and is the same owner
//! without it.
use std::sync::atomic::Ordering;

use v2_entry_flow::{FlowRecord, LedgerStart, Source};
use v2_execution_store::FlowMessage;
use v2_runtime_core::EvidenceSnapshot;

use super::spec::{T0, depth, market, operation};
use super::*;
use crate::entry_flow_host::FlowHost;

const BOTH: &str = "direction.mode = measure\nexecution.mode = shadow";

/// The instants of the records an owner publishes over `seconds` of a
/// quiet market, with or without the chain.
fn instants(mut owner: DirectionOwner, reader: &DirectionReader, seconds: u64) -> Vec<u64> {
    let evidence = EvidenceSnapshot::unavailable();
    for tenth in 0..seconds * 10 {
        let after_us = tenth * 100_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    reader
        .records
        .try_iter()
        .map(|record| record.instant_us())
        .collect()
}

#[test]
fn the_owner_hands_every_measurement_to_the_chain_and_publishes_the_same_records() {
    let settings = operation(BOTH);
    let (host, flow) = FlowHost::start(settings.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    let (owner, reader) = DirectionOwner::start(settings.clone()).unwrap();
    let with_chain = instants(owner.with_flow(Some(host)), &reader, 180);
    // One measurement per second, and the clock control once per minute.
    assert_eq!(with_chain.len(), 180);
    let mut clock = Vec::new();
    for message in flow.messages.try_iter() {
        match message {
            FlowMessage::Record(FlowRecord::Candidate(candidate)) => {
                assert_eq!(candidate.source, Source::Clock);
                clock.push(candidate.at_us);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(clock, [T0, T0 + 60_000_000, T0 + 120_000_000]);
    assert_eq!(flow.counters.failures.load(Ordering::Acquire), 0);
    // Without the chain the owner publishes exactly the same records.
    let (owner, reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    assert_eq!(instants(owner, &reader, 180), with_chain);
}
