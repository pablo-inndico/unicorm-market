//! A snapshot keeps the best levels of each side, best first.
use std::sync::Arc;

use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::row;

fn levels(start: f64, step: f64, count: usize) -> Arc<[BookLevel]> {
    (0..count)
        .map(|i| BookLevel {
            price: start + step * i as f64,
            quantity: 1.0 + i as f64,
        })
        .collect()
}

#[test]
fn levels_are_summed_into_one_bps_buckets_from_the_midpoint() {
    // Mid 10 000; a bucket is 1.0 wide. Bids at 9 999.5, 9 999.0, 9 998.5:
    // distances 0.5, 1.0, 1.5 -> buckets 0, 1, 1.
    let market = MarketStateSnapshot {
        bids: levels(9_999.5, -0.5, 3),
        asks: levels(10_000.5, 100.0, 3),
        ..MarketStateSnapshot::default()
    };
    let snapshot = row(&market, 7).unwrap();
    assert_eq!(snapshot.at_us, 7);
    assert!((snapshot.mid - 10_000.0).abs() < 1e-9);
    assert_eq!(snapshot.bids.len(), 2);
    assert!((snapshot.bids[0].0 - 10_000.0).abs() < 1e-9);
    assert!((snapshot.bids[0].1 - 1.0).abs() < 1e-9);
    assert!((snapshot.bids[1].0 - 9_999.0).abs() < 1e-9);
    assert!((snapshot.bids[1].1 - 5.0).abs() < 1e-9, "2 + 3");
    // Asks 100 bps apart: only the first lies within the kept buckets.
    assert_eq!(snapshot.asks.len(), 1);
}

#[test]
fn a_one_sided_book_gives_no_snapshot() {
    let market = MarketStateSnapshot {
        bids: levels(100.0, -0.1, 3),
        ..MarketStateSnapshot::default()
    };
    assert_eq!(row(&market, 7), None);
}
