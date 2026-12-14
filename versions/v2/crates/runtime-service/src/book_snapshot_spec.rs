//! A snapshot keeps the best levels of each side, best first.
use std::sync::Arc;

use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::{LEVELS, row};

fn levels(start: f64, step: f64, count: usize) -> Arc<[BookLevel]> {
    (0..count)
        .map(|i| BookLevel {
            price: start + step * i as f64,
            quantity: 1.0 + i as f64,
        })
        .collect()
}

#[test]
fn the_best_levels_of_each_side_are_kept() {
    let market = MarketStateSnapshot {
        bids: levels(100.0, -0.1, 30),
        asks: levels(100.2, 0.1, 5),
        ..MarketStateSnapshot::default()
    };
    let snapshot = row(&market, 7).unwrap();
    assert_eq!(snapshot.at_us, 7);
    assert!((snapshot.mid - 100.1).abs() < 1e-9);
    assert_eq!(snapshot.bids.len(), LEVELS);
    assert_eq!(snapshot.bids[0], (100.0, 1.0));
    assert_eq!(snapshot.asks.len(), 5);
}

#[test]
fn a_one_sided_book_gives_no_snapshot() {
    let market = MarketStateSnapshot {
        bids: levels(100.0, -0.1, 3),
        ..MarketStateSnapshot::default()
    };
    assert_eq!(row(&market, 7), None);
}
