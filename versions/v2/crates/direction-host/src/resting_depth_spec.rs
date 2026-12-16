use std::sync::Arc;

use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::RestingDepth;
use crate::Reading;

fn market(bids: &[(f64, f64)], asks: &[(f64, f64)]) -> MarketStateSnapshot {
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

fn read(readings: &[Reading], name: &str) -> Option<f64> {
    readings
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, value)| *value)
}

/// Midpoint 10 000: one basis point is 1. `far` is the size at 20 bps.
fn two_sided(far: f64) -> MarketStateSnapshot {
    market(
        &[(9_999.0, 1.0), (9_980.0, far), (9_960.0, 1.0)],
        &[(10_001.0, 1.0), (10_020.0, 2.0), (10_060.0, 1.0)],
    )
}

#[test]
fn depth_is_summed_within_each_distance_the_book_shows() {
    let mut depth = RestingDepth::default();
    depth.book(&two_sided(3.0));
    let out = depth.take();
    assert_eq!(read(&out, "rest_below_10"), Some(9_999.0));
    assert_eq!(read(&out, "rest_below_25"), Some(9_999.0 + 29_940.0));
    assert_eq!(read(&out, "rest_above_50"), Some(10_001.0 + 20_040.0));
    // The bids end at 40 bps: 50 bps is unknown, not smaller.
    assert_eq!(read(&out, "rest_below_50"), None);
    assert_eq!(read(&out, "gone_below_50"), None);
}

#[test]
fn depth_that_leaves_without_trading_is_gone_and_new_depth_is_added() {
    let mut depth = RestingDepth::default();
    depth.book(&two_sided(3.0));
    depth.book(&two_sided(1.0));
    depth.book(&two_sided(2.0));
    let out = depth.take();
    assert_eq!(read(&out, "gone_below_25"), Some(19_960.0));
    assert_eq!(read(&out, "added_below_25"), Some(9_980.0));
    assert_eq!(read(&out, "gone_below_10"), Some(0.0));
    assert_eq!(read(&out, "gone_above_25"), Some(0.0));
    // The sums start again; what rests is still known.
    let again = depth.take();
    assert_eq!(read(&again, "gone_below_25"), Some(0.0));
    assert_eq!(read(&again, "rest_below_25"), Some(9_999.0 + 19_960.0));
}

#[test]
fn depth_taken_by_a_trade_is_not_gone() {
    let mut depth = RestingDepth::default();
    depth.book(&two_sided(3.0));
    depth.traded(9_980.0, 2.0 * 9_980.0, false);
    depth.book(&two_sided(1.0));
    let out = depth.take();
    assert_eq!(read(&out, "gone_below_25"), Some(0.0));
    assert_eq!(read(&out, "added_below_25"), Some(0.0));
}

#[test]
fn nothing_compares_across_a_lost_book() {
    let mut depth = RestingDepth::default();
    depth.book(&two_sided(3.0));
    depth.interrupt();
    assert!(depth.take().is_empty());
    depth.book(&two_sided(1.0));
    assert_eq!(read(&depth.take(), "gone_below_25"), Some(0.0));
    depth.book(&market(&[], &[]));
    assert!(depth.take().is_empty());
}

#[test]
fn the_known_stretch_ends_where_the_book_was_first_cut() {
    let mut depth = RestingDepth::default();
    depth.book(&two_sided(3.0));
    assert_eq!(read(&depth.take(), "known_below"), Some(40.0));
    // The price falls 30: new bids show further down, but what rested
    // there before was never shown.
    let lower = market(
        &[(9_969.0, 1.0), (9_920.0, 1.0)],
        &[(9_971.0, 1.0), (10_060.0, 1.0)],
    );
    depth.book(&lower);
    let out = depth.take();
    assert_eq!(read(&out, "known_below"), Some(10.0));
    assert_eq!(read(&out, "known_above"), Some(90.3));
    let past = market(
        &[(9_949.0, 1.0), (9_920.0, 1.0)],
        &[(9_951.0, 1.0), (10_060.0, 1.0)],
    );
    depth.book(&past);
    assert_eq!(read(&depth.take(), "known_below"), Some(0.0));
}
