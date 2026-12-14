#![cfg(test)]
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
        last_update_id: after_us / 100_000 + 1,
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
    _: u64,
    _: u64,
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

#[test]
fn applied_scope_switch_warms_again_and_fences_queued_revisions() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let port = SettingsPort::new();
    let btc = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let eth = port.apply(SettingsCandidate::minimal("ETHUSDT")).unwrap();
    let (mut owner, _) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    assert!(owner.bind_scope(&btc, "BTCUSDT"));
    owner.state.apply(&depth(0), &market(0));
    assert!(owner.bind_scope(&btc, "BTCUSDT"));
    assert_eq!(owner.state.age_us(T0 + 10), 10);
    assert!(owner.bind_scope(&eth, "ETHUSDT"));
    assert_eq!(owner.state.age_us(T0 + 10), 0);
    assert!(!owner.bind_scope(&btc, "BTCUSDT"));
    assert!(!owner.bind_scope(&eth, "BTCUSDT"));
    assert!(Arc::ptr_eq(&owner.applied.as_ref().unwrap().0, &eth));
}

#[test]
fn continuing_trades_do_not_refresh_depth_and_idle_recovery_has_no_clock_regression() {
    use v2_runtime_core::{AggressorSide, AggressorTradeEvent, SourceIdentity, SourceVenue};
    let settings = operation("direction.mode = measure");
    let stale = settings.intake.book_stale_after_us;
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let book = market(0);
    let evidence = EvidenceSnapshot::unavailable();
    owner.observe(&depth(0), &book, &evidence);
    assert!(
        reader
            .records
            .try_recv()
            .unwrap()
            .reference_price()
            .is_some()
    );
    let trade = |dt, seq| {
        MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: seq,
                event_time_us: T0 + dt,
                receive_time_us: book.last_receive_time_us + dt,
                source_revision: 1,
                source_fingerprint: 1,
            },
            side: AggressorSide::Sell,
            price: 1.0,
            quantity: 5.0,
        })
    };
    let dt = stale + 1;
    owner.observe(&trade(dt, 2), &book, &evidence);
    assert!(
        owner.state.grid().now(T0 + dt).book.is_none(),
        "stale depth entered a rolling sample"
    );
    let frozen = reader.records.try_recv().unwrap();
    assert_eq!(
        (frozen.instant_us(), frozen.reference_price()),
        (T0 + dt, None)
    );
    owner.observe(&trade(dt, 2), &book, &evidence);
    // A new print a microsecond behind keeps its own time in the open step.
    owner.observe(&trade(dt - 1, 3), &book, &evidence);
    assert_eq!(owner.counters.duplicate.load(Ordering::Relaxed), 1);
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 0);
    assert_eq!(owner.last_observation_us, T0 + dt);
    owner.idle(book.last_receive_time_us + 2 * dt);
    owner.observe(&trade(dt + 1, 4), &book, &evidence);
    assert!(reader.records.try_recv().is_err());
    let fresh = 3 * dt;
    owner.observe(&depth(fresh), &market(fresh), &evidence);
    assert_eq!(reader.records.try_recv().unwrap().instant_us(), T0 + fresh);
}

#[test]
fn a_new_pair_discards_held_work_and_foreign_evidence_before_measurement() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let port = SettingsPort::new();
    let btc = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let session_btc = port.open_session().unwrap();
    assert!(Arc::ptr_eq(&session_btc, &btc));
    let settings = operation("direction.mode = measure");
    let op = settings.clone();
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let mut evidence = EvidenceSnapshot::unavailable();
    evidence.source_revision = btc.revision();
    evidence.source_fingerprint = btc.fingerprint();
    owner.checkpoint(&btc, T0);
    owner.queue_event(depth(0), market(0), &evidence, std::time::Instant::now());
    assert!(owner.wait_for_order().is_some());
    port.close_session().unwrap();
    let accepted_eth = port.apply(SettingsCandidate::minimal("ETHUSDT")).unwrap();
    let eth = port.open_session().unwrap();
    assert!(Arc::ptr_eq(&accepted_eth, &eth));
    let expected_scope = v2_direction_host::measurement_scope(&eth, &op);
    owner.checkpoint(&eth, T0 + 1);
    assert!(owner.wait_for_order().is_none());
    let mut eth_book = market(0);
    eth_book.symbol = "ETHUSDT".into();
    let mut eth_event = depth(0);
    if let MarketEvent::Depth(depth) = &mut eth_event {
        depth.symbol = "ETHUSDT".into();
    }
    owner.queue_event(
        eth_event.clone(),
        eth_book.clone(),
        &evidence,
        std::time::Instant::now(),
    );
    evidence.source_revision = eth.revision();
    evidence.source_fingerprint = eth.fingerprint();
    owner.queue_event(eth_event, eth_book, &evidence, std::time::Instant::now());
    owner.flush_order();
    let records: Vec<_> = reader.records.try_iter().collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].scope(), Some(expected_scope.as_str()));
    assert_eq!(reader.counters.foreign.load(Ordering::Relaxed), 1);
}

#[test]
fn fresh_depth_paces_the_idle_clock_while_exchange_time_catches_up() {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::start(settings).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    owner.observe(&depth(0), &market(0), &evidence);
    let receive = market(0).last_receive_time_us;
    owner.idle(receive + 10_000_000);
    for dt in [9_900_000, 10_100_000, 10_300_000] {
        let mut book = market(dt);
        book.last_receive_time_us += 400_000;
        owner.observe_at(&depth(dt), &book, &evidence, book.last_receive_time_us);
        owner.idle(book.last_receive_time_us + 100_000);
    }
    let rows: Vec<_> = reader.records.try_iter().map(|r| r.instant_us()).collect();
    assert_eq!(rows, [T0, T0 + 10_100_000]);
}

#[test]
fn an_update_delayed_before_evidence_handoff_is_already_blind_at_release() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let applied = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let keys = operation("direction.mode = measure");
    let release = || T0 + 10_000_000;
    let delayed = release() - keys.intake.book_stale_after_us - 100_000;
    let (owner, reader) = DirectionOwner::start(keys).unwrap();
    let mut owner = owner.with_clock(release);
    owner.bind_scope(&applied, "BTCUSDT");
    let mut evidence = EvidenceSnapshot::unavailable();
    evidence.source_revision = applied.revision();
    evidence.source_fingerprint = applied.fingerprint();
    let mut book = market(0);
    book.last_receive_time_us = delayed;
    let mut event = depth(0);
    if let MarketEvent::Depth(d) = &mut event {
        d.received_time_us = delayed;
    }
    owner.queue_event(event, book, &evidence, std::time::Instant::now());
    owner.flush_order();
    let record = reader.records.try_recv().unwrap();
    assert!(
        record.reference_price().is_none(),
        "a queue handoff cannot renew exchange data"
    );
}
