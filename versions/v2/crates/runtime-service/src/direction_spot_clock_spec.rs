#![cfg(test)]
//! A spot book quote carries no venue time: the adapter stamps it with the
//! local receive clock, which runs ahead of the futures venue clock by the
//! network delay. It must never order or age futures observations.
use std::sync::atomic::Ordering;

use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, EvidenceSnapshot, MarketEvent, SettingsCandidate,
    SettingsPort, SourceIdentity, SourceVenue, SpotBookEvent,
};

use super::spec::{T0, depth, market, operation};
use super::*;

fn identity(venue: SourceVenue, sequence: u64, at_us: u64, scope: (u64, u64)) -> SourceIdentity {
    SourceIdentity {
        venue,
        instrument: "BTCUSDT".into(),
        sequence,
        event_time_us: at_us,
        receive_time_us: at_us,
        source_revision: scope.0,
        source_fingerprint: scope.1,
    }
}

/// A quote stamped `local_us` after `T0` on the local receive clock.
fn spot_quote(sequence: u64, local_us: u64, scope: (u64, u64)) -> MarketEvent {
    MarketEvent::SpotBook(SpotBookEvent {
        source: identity(SourceVenue::Spot, sequence, T0 + local_us, scope),
        best_bid: 99.99,
        bid_quantity: 1.0,
        best_ask: 100.01,
        ask_quantity: 1.0,
    })
}

fn futures_trade(sequence: u64, after_us: u64, scope: (u64, u64)) -> MarketEvent {
    MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: identity(
            SourceVenue::FuturesPerpetual,
            sequence,
            T0 + after_us,
            scope,
        ),
        side: AggressorSide::Buy,
        price: 100.0,
        quantity: 1.0,
    })
}

#[test]
fn locally_stamped_spot_quotes_never_make_futures_events_late() {
    let applied = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (owner, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut owner = owner.with_clock(|| T0 + 1_000_000);
    owner.bind_scope(&applied, "BTCUSDT");
    let mut evidence = EvidenceSnapshot::unavailable();
    evidence.source_revision = applied.revision();
    evidence.source_fingerprint = applied.fingerprint();
    let scope = (applied.revision(), applied.fingerprint());
    let now = std::time::Instant::now();
    let mut queue = |event, book| owner.queue_event(event, book, &evidence, now);
    // As measured on the live feed: spot quotes arrive stamped about 300 ms
    // ahead of the venue time of the futures frames that follow them.
    queue(depth(0), market(0));
    queue(spot_quote(1, 300_000, scope), market(0));
    queue(spot_quote(2, 560_000, scope), market(0));
    queue(depth(200_000), market(200_000));
    queue(futures_trade(7, 250_000, scope), market(200_000));
    queue(spot_quote(3, 820_000, scope), market(200_000));
    queue(depth(300_000), market(300_000));
    owner.flush_order();
    assert_eq!(owner.counters.foreign.load(Ordering::Relaxed), 0);
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 0);
    assert_eq!(owner.state.refused().late, 0);
    assert_eq!(
        owner.last_observation_us,
        T0 + 300_000,
        "the futures clock follows the venue, never the local spot stamp"
    );
    assert!(
        owner
            .state
            .grid()
            .now(T0 + 300_000)
            .beside
            .spot_mid
            .is_some()
    );
}
