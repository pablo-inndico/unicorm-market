//! The direction owner measures after acceptance and can never hold it up.
use std::sync::Arc;
use std::sync::atomic::Ordering;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};
use v2_runtime_core::{
    BookLevel, BookValidity, DepthDelta, EvidenceSnapshot, InstrumentGrid, MarketEvent,
    MarketStateSnapshot,
};

use super::*;

pub(crate) const T0: u64 = 1_796_774_400_000_000;

pub(crate) fn operation(text: &str) -> Arc<OperationSnapshot> {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

/// A valid two-sided book last updated `after_us` after `T0`.
pub(crate) fn market(after_us: u64) -> MarketStateSnapshot {
    let level = |price, quantity| BookLevel { price, quantity };
    MarketStateSnapshot {
        symbol: "BTCUSDT".into(),
        validity: BookValidity::Valid,
        last_exchange_time_us: T0 + after_us,
        last_receive_time_us: T0 + after_us + 40_000,
        bids: vec![level(99.98, 2.0)].into(),
        asks: vec![level(100.02, 3.0)].into(),
        ..MarketStateSnapshot::default()
    }
}

/// An accepted depth event at `after_us` after `T0`; its update id grows
/// with its time.
pub(crate) fn depth(after_us: u64) -> MarketEvent {
    let update = after_us / 100_000 + 1;
    MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".into(),
        first_update_id: update,
        final_update_id: update,
        previous_final_update_id: Some(update - 1),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: Vec::new(),
        asks: Vec::new(),
        exchange_time_us: T0 + after_us,
        received_time_us: T0 + after_us + 40_000,
    })
}

#[test]
fn with_the_mode_off_there_is_no_owner_at_all() {
    assert!(DirectionOwner::start(operation("")).is_none());
    assert!(DirectionOwner::start(operation("direction.mode = off")).is_none());
    assert!(DirectionOwner::start(operation("direction.mode = measure")).is_some());
}

#[test]
fn one_record_is_published_per_decision_instant_of_the_timing_rung() {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::start(Arc::clone(&settings)).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    // The fast timing rung is one second of exchange time.
    for after_us in [0, 400_000, 1_000_000, 1_200_000, 2_500_000] {
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    let instants: Vec<u64> = reader
        .records
        .try_iter()
        .map(|record| record.instant_us())
        .collect();
    assert_eq!(instants, [T0, T0 + 1_000_000, T0 + 2_500_000]);
    assert_eq!(reader.counters.published.load(Ordering::Acquire), 3);
    let again = DirectionOwner::start(settings).unwrap();
    assert_eq!(again.1.records.try_iter().count(), 0);
}

#[test]
fn a_reader_that_never_reads_costs_records_and_never_blocks_the_owner() {
    let settings = operation("direction.mode = measure\ndirection.log_capacity = 16");
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    for second in 0..20_u64 {
        owner.observe(
            &depth(second * 1_000_000),
            &market(second * 1_000_000),
            &evidence,
        );
    }
    assert_eq!(reader.counters.published.load(Ordering::Acquire), 16);
    assert_eq!(reader.counters.dropped.load(Ordering::Acquire), 4);
    drop(reader);
    // A reader that went away costs records too, never a panic.
    owner.observe(&depth(30_000_000), &market(30_000_000), &evidence);
}

fn broken(
    _: &MarketStateSnapshot,
    _: &EvidenceSnapshot,
    _: &RollingState,
    _: &OperationSnapshot,
) -> Option<v2_direction_host::Measurement> {
    panic!("a measurement that fails")
}

#[test]
fn a_measurement_that_panics_disables_the_owner_and_reaches_nobody_else() {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::with_measure(settings, broken).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    owner.observe(&depth(0), &market(0), &evidence);
    owner.observe(&depth(5_000_000), &market(5_000_000), &evidence);
    assert_eq!(reader.counters.failures.load(Ordering::Acquire), 1);
    assert_eq!(reader.records.try_iter().count(), 0);
}

#[test]
fn every_accepted_event_feeds_the_rolling_state_the_record_is_measured_over() {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    for second in 0..5_u64 {
        let after_us = second * 1_000_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    let record = reader.records.try_iter().last().unwrap();
    let book = record
        .evidence()
        .iter()
        .find(|read| read.piece() == "depth_imbalance");
    // The accepted book is three asks to two bids: the piece reads it
    // from the state instead of still warming up.
    assert!(book.unwrap().signed_strength_at(record.instant_us()) < 0.0);
}
