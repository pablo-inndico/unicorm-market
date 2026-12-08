//! Actual checksum work is test-only and separate from elapsed-time measurements.
use super::*;
use crate::{
    MarketApplyOutcome, MarketEvent, SessionRuntime, SettingsCandidate, SettingsPort, TradeEvent,
};
use std::cell::Cell;
#[path = "stale_recovery_spec.rs"]
mod stale_recovery;
thread_local! { static WORK: Cell<(u64,usize)> = const { Cell::new((0,0)) }; }
pub(crate) fn note_scan(levels: usize) {
    WORK.with(|c| {
        let (calls, n) = c.get();
        c.set((calls + 1, n + levels));
    });
}
fn reset() {
    WORK.with(|c| c.set((0, 0)));
}
fn work() -> (u64, usize) {
    WORK.with(Cell::get)
}
fn level(price: u64, quantity: u64) -> ExactBookLevel {
    InstrumentGrid::decimal_atoms()
        .parse_exact_level(&price.to_string(), &quantity.to_string())
        .unwrap()
}
fn source(epoch: u64) -> DepthSnapshot {
    DepthSnapshot {
        symbol: "BTCUSDT".into(),
        last_update_id: 100,
        source_generation: epoch,
        grid: InstrumentGrid::decimal_atoms(),
        bids: (0..1000).map(|n| level(10_000 - n, 1)).collect(),
        asks: (0..1000).map(|n| level(10_001 + n, 1)).collect(),
        exchange_time_us: 1_000,
        received_time_us: 1_001,
    }
}
fn delta() -> DepthDelta {
    DepthDelta {
        symbol: "BTCUSDT".into(),
        first_update_id: 100,
        final_update_id: 101,
        previous_final_update_id: Some(100),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![level(9_001, 2)],
        asks: vec![],
        exchange_time_us: 1_100,
        received_time_us: 1_101,
    }
}

#[test]
fn accepted_trade_and_repeated_session_views_do_not_rescan_l1000() {
    let port = SettingsPort::new();
    port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let mut runtime = SessionRuntime::new(port, 32);
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(source(1)))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    let before = runtime.market_snapshot();
    assert_eq!(
        (before.retained_bid_levels, before.retained_ask_levels),
        (1000, 1000)
    );
    reset();
    for id in 1..=8 {
        assert_eq!(
            runtime
                .accept_market_input(&MarketEvent::Trade(TradeEvent {
                    symbol: "BTCUSDT".into(),
                    trade_id: id,
                    price: 10_000.0,
                    quantity: 1.0,
                    exchange_time_us: 1_200 + id,
                    received_time_us: 1_201 + id
                }))
                .unwrap(),
            MarketApplyOutcome::Accepted
        );
        let view = runtime.market_snapshot();
        assert_eq!(view.checksum, before.checksum);
        assert!(Arc::ptr_eq(&view.exact_bids, &before.exact_bids));
        assert!(Arc::ptr_eq(&view.exact_asks, &before.exact_asks));
    }
    assert_eq!(
        work(),
        (0, 0),
        "unrelated trades and cached views traversed the full canonical book"
    );
}

#[test]
fn accepted_deep_delta_changes_checksum_without_changing_the_top_twenty() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    assert_eq!(
        book.apply_snapshot_event(&source(1)),
        BookApplyOutcome::Applied
    );
    let held = book.snapshot();
    assert_eq!(book.apply_delta(&delta()), BookApplyOutcome::Applied);
    let updated = book.snapshot();
    assert_ne!(updated.checksum, held.checksum);
    assert_eq!(updated.selected_view().bids, held.selected_view().bids);
    assert_eq!(updated.checksum, checksum(&book.bids, &book.asks));
    assert_eq!(held.exact_bids[999].quantity, level(9_001, 1).quantity);
}

#[test]
fn rejected_stale_and_crossed_updates_preserve_checksum_and_accepted_values() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    book.apply_snapshot_event(&source(1));
    let held = book.snapshot();
    let mut crossed = delta();
    crossed.bids = vec![level(20_000, 1)];
    assert_eq!(book.apply_delta(&crossed), BookApplyOutcome::Unavailable);
    assert_eq!(book.snapshot().checksum, held.checksum);
    assert_eq!(book.snapshot().exact_bids, held.exact_bids);
    assert_eq!(book.snapshot().checksum, checksum(&book.bids, &book.asks));
    assert_eq!(
        book.apply_snapshot_event(&source(2)),
        BookApplyOutcome::Applied
    );
    let mut stale = delta();
    stale.source_generation = 2;
    stale.first_update_id = 98;
    stale.final_update_id = 99;
    assert_eq!(book.apply_delta(&stale), BookApplyOutcome::Stale);
    assert_eq!(book.snapshot().checksum, held.checksum);
    assert!(book.set_view_depth(BookDepth::L1000));
    assert_eq!(book.snapshot().checksum, held.checksum);
    book.mark_stale();
    assert_eq!(book.snapshot().checksum, held.checksum);
}

#[test]
fn empty_and_invalidated_books_keep_the_original_checksum_algorithm() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    assert_eq!(book.snapshot().checksum, checksum(&book.bids, &book.asks));
    let mut invalid = source(1);
    invalid.last_update_id = 0;
    assert_eq!(
        book.apply_snapshot_event(&invalid),
        BookApplyOutcome::Unavailable
    );
    assert_eq!(book.snapshot().checksum, checksum(&book.bids, &book.asks));
    book.apply_snapshot_event(&source(1));
    let expected = book.snapshot().checksum;
    assert!(book.invalidate_active_generation("test source loss"));
    assert_eq!(book.snapshot().checksum, expected);
}
