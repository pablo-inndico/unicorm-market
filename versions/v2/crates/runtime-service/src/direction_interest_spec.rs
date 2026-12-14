#![cfg(test)]
//! A polled open interest reaches the rolling state although the venue
//! stamps it seconds behind the streams.
use std::sync::atomic::Ordering;

use v2_runtime_core::{
    EvidenceSnapshot, MarketEvent, OpenInterestSample, SourceIdentity, SourceVenue,
};

use super::spec::{T0, depth, market, operation};
use super::*;

const SECOND: u64 = 1_000_000;

fn interest(after_us: u64, base: f64) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence: 1,
            event_time_us: T0 + after_us,
            receive_time_us: T0 + after_us + 3 * SECOND,
            source_revision: 1,
            source_fingerprint: 1,
        },
        open_interest_base: base,
        requested_cadence_us: 5 * SECOND,
        observed_cadence_us: Some(5 * SECOND),
        rate_limited: false,
    })
}

#[test]
fn an_open_interest_stamped_behind_the_book_is_taken_and_not_late() {
    let (mut owner, _reader) =
        DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    let book = market(10 * SECOND);
    owner.observe(&depth(10 * SECOND), &book, &evidence);
    // The venue's snapshot is three seconds older than the book.
    owner.observe(&interest(7 * SECOND, 100_000.0), &book, &evidence);
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 0);
    let level = owner.state.grid().now(T0 + 10 * SECOND).open_interest_base;
    assert_eq!(level, Some(100_000.0));
    owner.observe(&interest(7 * SECOND, 100_000.0), &book, &evidence);
    assert_eq!(owner.counters.duplicate.load(Ordering::Relaxed), 1);
}
