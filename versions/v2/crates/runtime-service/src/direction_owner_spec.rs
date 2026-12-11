//! The direction owner measures after acceptance and can never hold it up.
use std::sync::Arc;
use std::sync::atomic::Ordering;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};
use v2_runtime_core::{BookLevel, BookValidity, EvidenceSnapshot, MarketStateSnapshot};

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
        owner.observe(&market(after_us), &evidence);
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
        owner.observe(&market(second * 1_000_000), &evidence);
    }
    assert_eq!(reader.counters.published.load(Ordering::Acquire), 16);
    assert_eq!(reader.counters.dropped.load(Ordering::Acquire), 4);
    drop(reader);
    // A reader that went away costs records too, never a panic.
    owner.observe(&market(30_000_000), &evidence);
}

fn broken(
    _: &MarketStateSnapshot,
    _: &EvidenceSnapshot,
    _: &OperationSnapshot,
) -> Option<v2_direction_host::Measurement> {
    panic!("a measurement that fails")
}

#[test]
fn a_measurement_that_panics_disables_the_owner_and_reaches_nobody_else() {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::with_measure(settings, broken).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    owner.observe(&market(0), &evidence);
    owner.observe(&market(5_000_000), &evidence);
    assert_eq!(reader.counters.failures.load(Ordering::Acquire), 1);
    assert_eq!(reader.records.try_iter().count(), 0);
}
