#![cfg(test)]
//! A trade keeps its own venue time. Arriving after a newer depth frame of
//! another stream does not make it late; only a closed grid step, its own
//! stream's order or a duplicate do. A trade never ages or renews the book.
use std::sync::atomic::Ordering;

use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, EvidenceSnapshot, MarketEvent, SettingsCandidate,
    SettingsPort, SourceIdentity, SourceVenue,
};

use super::spec::{T0, depth, market, operation};
use super::*;

fn trade(sequence: u64, after_us: u64, scope: (u64, u64)) -> MarketEvent {
    MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence,
            event_time_us: T0 + after_us,
            receive_time_us: T0 + after_us + 300_000,
            source_revision: scope.0,
            source_fingerprint: scope.1,
        },
        side: AggressorSide::Buy,
        price: 100.0,
        quantity: 1.0,
    })
}

fn bought(owner: &DirectionOwner, after_us: u64) -> f64 {
    owner.state.grid().now(T0 + after_us).flow.buy_base
}

#[test]
fn a_trade_older_than_the_paired_book_keeps_its_own_time() {
    let applied = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (owner, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut owner = owner.with_clock(|| T0 + 700_000);
    owner.bind_scope(&applied, "BTCUSDT");
    let mut evidence = EvidenceSnapshot::unavailable();
    evidence.source_revision = applied.revision();
    evidence.source_fingerprint = applied.fingerprint();
    let scope = (applied.revision(), applied.fingerprint());
    let now = std::time::Instant::now();
    let mut queue = |event, book| owner.queue_event(event, book, &evidence, now);
    queue(depth(100_000), market(100_000));
    queue(depth(200_000), market(200_000));
    owner.flush_order();
    // Venue times 120 ms and 150 ms: before the depth frame at 200 ms that
    // the book already holds, after the last observation's closed step.
    let mut queue = |event, book| owner.queue_event(event, book, &evidence, now);
    queue(trade(1, 120_000, scope), market(200_000));
    queue(trade(2, 150_000, scope), market(200_000));
    owner.flush_order();
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 0);
    assert_eq!(bought(&owner, 200_000), 2.0);
    assert_eq!(
        owner.last_observation_us,
        T0 + 200_000,
        "an older trade never moves the observation clock back"
    );
}

#[test]
fn a_trade_from_a_closed_step_or_out_of_its_own_order_stays_late() {
    let applied = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (owner, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut owner = owner.with_clock(|| T0 + 2_700_000);
    owner.bind_scope(&applied, "BTCUSDT");
    let mut evidence = EvidenceSnapshot::unavailable();
    evidence.source_revision = applied.revision();
    evidence.source_fingerprint = applied.fingerprint();
    let scope = (applied.revision(), applied.fingerprint());
    let now = std::time::Instant::now();
    let mut queue = |event, book| owner.queue_event(event, book, &evidence, now);
    queue(depth(100_000), market(100_000));
    queue(trade(5, 1_200_000, scope), market(100_000));
    queue(depth(2_100_000), market(2_100_000));
    owner.flush_order();
    let taken = bought(&owner, 2_100_000);
    let mut queue = |event, book| owner.queue_event(event, book, &evidence, now);
    // The grid step of one second that held 1.2 s is closed.
    queue(trade(6, 1_900_000, scope), market(2_100_000));
    // Its own stream already delivered sequence 5.
    queue(trade(4, 2_050_000, scope), market(2_100_000));
    owner.flush_order();
    assert_eq!(bought(&owner, 2_100_000), taken);
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 1);
    assert_eq!(owner.counters.duplicate.load(Ordering::Relaxed), 1);
}
