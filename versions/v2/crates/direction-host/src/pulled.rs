//! Depth withdrawn near the price without being traded.
//!
//! Definition: between two consecutive books, for each band within
//! `level_map.pull_reach_bands` of the band the last trade printed in, on
//! the side facing the price (asks above it, bids below it):
//! `pulled = max(0, depth_before - depth_after - traded_between)`, where
//! `traded_between` is the notional traded in that band between the two
//! books. The band the price trades in is left to `pressure`.
//!
//! Rationale: displayed liquidity that disappears as the price arrives,
//! without trading, is the footprint of spoofing or of quotes that flee
//! (Lee, Eom and Park (2013), "Microstructure-based manipulation:
//! strategic behavior and performance of spoofing traders", Journal of
//! Financial Markets 16(2); Cartea, Jaimungal and Wang (2020), "Spoofing
//! and price manipulation in order-driven markets", Applied Mathematical
//! Finance 27(1-2)). A floor whose bids flee does not hold.
//! Honest status: ordinary cancels are not told from spoofing; the
//! amount is a net reading, and a band that both adds and cancels between
//! two books shows only the net.
//! Hypothesis: bands with a high pulled share break more often than bands
//! that hold their depth. Validation: the level map in the record and the
//! follow-ups by pulled share of the zone ahead.
use std::collections::BTreeMap;

use v2_runtime_core::MarketStateSnapshot;

/// The facing depth of the last book and what traded since, per band.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Pulls {
    reach: i64,
    /// Band of the last trade.
    at: Option<i64>,
    facing: BTreeMap<i64, f64>,
    traded: BTreeMap<i64, f64>,
}

impl Pulls {
    pub(crate) fn new(reach: u64) -> Self {
        Self {
            reach: i64::try_from(reach).unwrap_or(i64::MAX).max(1),
            ..Self::default()
        }
    }

    /// A trade of `quote` printed in `band`.
    pub(crate) fn traded(&mut self, band: i64, quote: f64) {
        self.at = Some(band);
        if quote.is_finite() && quote > 0.0 {
            *self.traded.entry(band).or_insert(0.0) += quote;
        }
    }

    /// The book was lost: nothing before it compares.
    pub(crate) fn interrupt(&mut self) {
        self.facing.clear();
        self.traded.clear();
    }

    /// A new book: the depth each facing band lost without trading since
    /// the last one, as `(band, pulled)` with `pulled > 0`.
    pub(crate) fn book(
        &mut self,
        market: &MarketStateSnapshot,
        index: impl Fn(f64) -> Option<i64>,
    ) -> Vec<(i64, f64)> {
        let Some(at) = self.at else {
            return Vec::new();
        };
        let mut now: BTreeMap<i64, f64> = BTreeMap::new();
        let mut add = |price: f64, quantity: f64, above: bool| {
            let Some(band) = index(price) else { return };
            let facing = if above { band > at } else { band < at };
            let amount = price * quantity;
            if facing && band.abs_diff(at) <= self.reach.unsigned_abs() && amount.is_finite() {
                *now.entry(band).or_insert(0.0) += amount.max(0.0);
            }
        };
        for level in market.asks.iter() {
            add(level.price, level.quantity, true);
        }
        for level in market.bids.iter() {
            add(level.price, level.quantity, false);
        }
        let pulled = self
            .facing
            .iter()
            .filter(|(band, _)| band.abs_diff(at) <= self.reach.unsigned_abs() && **band != at)
            .filter_map(|(band, before)| {
                let after = now.get(band).copied().unwrap_or(0.0);
                let traded = self.traded.get(band).copied().unwrap_or(0.0);
                let gone = before - after - traded;
                (gone > 0.0).then_some((*band, gone))
            })
            .collect();
        self.facing = now;
        self.traded.clear();
        pulled
    }
}

#[cfg(test)]
#[path = "pulled_spec.rs"]
mod spec;
