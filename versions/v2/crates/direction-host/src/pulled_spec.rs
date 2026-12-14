use std::sync::Arc;

use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::Pulls;

/// Bands of width 1 price unit: band = floor(price).
fn index(price: f64) -> Option<i64> {
    Some(price.floor() as i64)
}

fn book(bids: &[(f64, f64)], asks: &[(f64, f64)]) -> MarketStateSnapshot {
    let levels = |side: &[(f64, f64)]| -> Arc<[BookLevel]> {
        side.iter()
            .map(|&(price, quantity)| BookLevel { price, quantity })
            .collect()
    };
    MarketStateSnapshot {
        bids: levels(bids),
        asks: levels(asks),
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn asks_withdrawn_as_buyers_approach_are_pulled_net_of_what_traded() {
    let mut pulls = Pulls::new(3);
    pulls.traded(100, 1.0);
    // Band 102 shows 10 at 102: 1 020 of asks.
    assert!(
        pulls
            .book(&book(&[(99.0, 5.0)], &[(102.0, 10.0)]), index)
            .is_empty()
    );
    // 204 trades in band 102, then the price is back in band 101.
    pulls.traded(102, 204.0);
    pulls.traded(101, 1.0);
    let pulled = pulls.book(&book(&[(99.0, 5.0)], &[(102.0, 3.0)]), index);
    // 1 020 before, 306 after, 204 traded: 510 pulled.
    assert_eq!(pulled, vec![(102, 510.0)]);
}

#[test]
fn far_bands_the_traded_band_and_growing_depth_are_not_pulled() {
    let mut pulls = Pulls::new(2);
    pulls.traded(100, 1.0);
    let first = book(
        &[(100.5, 10.0), (97.0, 10.0)],
        &[(101.0, 10.0), (110.0, 10.0)],
    );
    assert!(pulls.book(&first, index).is_empty());
    // Everything vanishes except band 101, which grows.
    let second = book(&[], &[(101.0, 20.0)]);
    let pulled = pulls.book(&second, index);
    // Band 100 is the traded band, 97 and 110 are beyond the reach of 2,
    // band 101 grew: nothing is pulled.
    assert!(pulled.is_empty(), "{pulled:?}");
}

#[test]
fn bids_below_count_on_the_way_down() {
    let mut pulls = Pulls::new(3);
    pulls.traded(100, 1.0);
    pulls.book(&book(&[(98.0, 10.0)], &[]), index);
    let pulled = pulls.book(&book(&[(98.0, 4.0)], &[]), index);
    assert_eq!(pulled, vec![(98, 588.0)]);
}
