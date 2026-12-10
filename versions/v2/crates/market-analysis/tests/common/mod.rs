#![allow(dead_code)]
use std::sync::Arc;
use v2_analysis_contracts::BookInput;
use v2_runtime_core::*;

pub fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    c.book_analysis.band_edges_bps = vec![5., 10., 100.];
    SettingsPort::new().apply(c).unwrap()
}
pub fn input(
    s: SharedSettingsSnapshot,
    bids: &[(f64, f64)],
    asks: &[(f64, f64)],
    at: u64,
) -> BookInput {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    let levels = |v: &[(f64, f64)]| {
        v.iter()
            .map(|&(price, quantity)| BookLevel { price, quantity })
            .collect()
    };
    assert_eq!(
        book.apply_snapshot(1, levels(bids), levels(asks), at),
        BookApplyOutcome::Applied
    );
    let mut market = book.snapshot();
    market.last_update_id = at;
    BookInput {
        schema_version: 1,
        settings: s,
        market: Arc::new(market),
        route: "fixture-normal".into(),
        revision: at,
        published_at_us: at,
    }
}
pub fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9, "{a} != {b}");
}
