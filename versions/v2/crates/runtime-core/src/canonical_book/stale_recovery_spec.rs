//! A Stale book is late, not lost: an exactly chained delta restores it in
//! place, while any sequence break keeps the existing GapDetected path.
use super::super::*;

fn level(price: u64, quantity: u64) -> ExactBookLevel {
    InstrumentGrid::decimal_atoms()
        .parse_exact_level(&price.to_string(), &quantity.to_string())
        .unwrap()
}

fn snapshot() -> DepthSnapshot {
    DepthSnapshot {
        symbol: "BTCUSDT".into(),
        last_update_id: 100,
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![level(9_000, 1)],
        asks: vec![level(9_010, 1)],
        exchange_time_us: 1_000,
        received_time_us: 1_001,
    }
}

fn delta(first: u64, last: u64, previous: u64) -> DepthDelta {
    DepthDelta {
        symbol: "BTCUSDT".into(),
        first_update_id: first,
        final_update_id: last,
        previous_final_update_id: Some(previous),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![level(9_001, 2)],
        asks: vec![],
        exchange_time_us: 9_000,
        received_time_us: 9_001,
    }
}

fn streaming_book() -> LocalOrderBook {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    assert_eq!(
        book.apply_snapshot_event(&snapshot()),
        BookApplyOutcome::Applied
    );
    assert_eq!(
        book.apply_delta(&delta(100, 105, 99)),
        BookApplyOutcome::Applied
    );
    assert!(book.mark_stale());
    book
}

#[test]
fn an_exactly_chained_delta_restores_a_stale_book_in_place() {
    let mut book = streaming_book();
    assert_eq!(
        book.apply_delta(&delta(106, 110, 105)),
        BookApplyOutcome::Applied
    );
    let view = book.snapshot();
    assert_eq!(view.validity, BookValidity::Valid);
    assert_eq!(view.loss_reason, None);
    assert_eq!(view.source_generation, 1);
    assert_eq!(view.last_update_id, 110);
    assert_eq!(view.last_receive_time_us, 9_001);
    assert_eq!(book.stale_recoveries(), 1);
}

#[test]
fn a_stale_book_whose_next_delta_does_not_chain_reports_a_gap() {
    let mut book = streaming_book();
    assert_eq!(
        book.apply_delta(&delta(108, 110, 107)),
        BookApplyOutcome::GapDetected
    );
    assert_eq!(book.validity(), BookValidity::GapDetected);
    assert_eq!(book.stale_recoveries(), 0);
}

#[test]
fn a_duplicate_delta_does_not_restore_a_stale_book() {
    let mut book = streaming_book();
    assert_eq!(
        book.apply_delta(&delta(100, 105, 99)),
        BookApplyOutcome::Stale
    );
    assert_eq!(book.validity(), BookValidity::Stale);
    assert_eq!(book.stale_recoveries(), 0);
}

#[test]
fn a_stale_book_from_an_older_generation_is_never_restored() {
    let mut book = streaming_book();
    let mut late = delta(106, 110, 105);
    late.source_generation = 2;
    assert_eq!(book.apply_delta(&late), BookApplyOutcome::Unavailable);
    assert_eq!(book.validity(), BookValidity::Stale);
}

#[test]
fn an_invalidated_generation_stays_invalid_after_a_chained_delta() {
    let mut book = streaming_book();
    assert!(book.invalidate_active_generation("upstream loss"));
    assert_eq!(
        book.apply_delta(&delta(106, 110, 105)),
        BookApplyOutcome::Unavailable
    );
    assert_eq!(book.validity(), BookValidity::GapDetected);
}

#[test]
fn the_session_runtime_accepts_the_chained_delta_that_restores_a_stale_book() {
    use crate::{MarketApplyOutcome, MarketEvent, SessionRuntime, SettingsCandidate, SettingsPort};
    let port = SettingsPort::new();
    port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let mut runtime = SessionRuntime::new(port, 32);
    let accept = |runtime: &mut SessionRuntime, event: MarketEvent| {
        runtime.accept_market_input(&event).unwrap()
    };
    assert_eq!(
        accept(&mut runtime, MarketEvent::DepthSnapshot(snapshot())),
        MarketApplyOutcome::Accepted
    );
    assert_eq!(
        accept(&mut runtime, MarketEvent::Depth(delta(100, 105, 99))),
        MarketApplyOutcome::Accepted
    );
    assert!(runtime.mark_market_stale_at(9_001 + 3_000_001, 3_000_000));
    assert_eq!(runtime.market_snapshot().validity, BookValidity::Stale);
    assert_eq!(
        accept(&mut runtime, MarketEvent::Depth(delta(106, 110, 105))),
        MarketApplyOutcome::Accepted
    );
    assert_eq!(runtime.market_snapshot().validity, BookValidity::Valid);
}
