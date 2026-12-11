//! Price bands with memory: what traded and what was liquidated at each
//! price, and how much of the displayed depth persisted.
//!
//! Bands are absolute: band `i` holds the prices in `[r^i, r^(i+1))` with
//! `r = 1 + band_width_bps / 10_000`, so a band does not move when the
//! midpoint does and notional can be accumulated in it.
//!
//! Traded and liquidated notional are kept for two epochs of the longest
//! context window and then forgotten, so a band remembers between one and
//! two windows. Persistence is the share of a band's displayed depth that
//! was already displayed at the last checkpoint, taken every
//! `zones.valid_for_us`: `min(then, now) / now`. Before the first
//! checkpoint nothing is known to have persisted and the share is zero.
//! Both rules are hypotheses of this host. Memory is `band_capacity`
//! bands; beyond it the band farthest from the newest trade is dropped.
use std::collections::BTreeMap;

use v2_entry_signals::PriceBand;
use v2_entry_signals::units::{DurationMicros, PriceQuotePerBase, QuoteAmount, UnixMicros};
use v2_operation_settings::OperationSnapshot;
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

/// Notional of the current and the previous epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tally {
    traded: [QuoteAmount; 2],
    liquidated: [QuoteAmount; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BandMemory {
    log_ratio: f64,
    capacity: usize,
    epoch_us: DurationMicros,
    checkpoint_us: DurationMicros,
    epoch: Option<u64>,
    tallies: BTreeMap<i64, Tally>,
    checkpoint_at_us: Option<UnixMicros>,
    resting_then: BTreeMap<i64, QuoteAmount>,
}

/// Displayed depth of `market` per band index, in quote units.
fn resting(market: &MarketStateSnapshot, index: impl Fn(f64) -> Option<i64>) -> BTreeMap<i64, f64> {
    let mut resting = BTreeMap::new();
    let levels = market.bids.iter().chain(market.asks.iter());
    for &BookLevel { price, quantity } in levels {
        let amount = price * quantity;
        if let Some(band) = index(price).filter(|_| amount.is_finite() && amount >= 0.0) {
            *resting.entry(band).or_insert(0.0) += amount;
        }
    }
    resting
}

impl BandMemory {
    pub(crate) fn new(settings: &OperationSnapshot) -> Self {
        let keys = &settings.direction;
        Self {
            log_ratio: crate::edge::fraction_of_bps(keys.host.band_width_bps).ln_1p(),
            capacity: keys.host.band_capacity,
            epoch_us: keys.ladder.context_long_us.max(1),
            checkpoint_us: keys.zones.valid_for_us.max(1),
            epoch: None,
            tallies: BTreeMap::new(),
            checkpoint_at_us: None,
            resting_then: BTreeMap::new(),
        }
    }

    fn index(&self, price: PriceQuotePerBase) -> Option<i64> {
        let position = (price.ln() / self.log_ratio).floor();
        (price.is_finite() && price > 0.0 && position.is_finite()).then_some(position as i64)
    }

    fn tally(&mut self, now_us: UnixMicros, price: PriceQuotePerBase) -> Option<&mut Tally> {
        let band = self.index(price)?;
        self.forget(now_us, band);
        Some(self.tallies.entry(band).or_default())
    }

    /// Adds `quote` traded at `price`.
    pub(crate) fn traded(
        &mut self,
        now_us: UnixMicros,
        price: PriceQuotePerBase,
        quote: QuoteAmount,
    ) {
        if let Some(tally) = self
            .tally(now_us, price)
            .filter(|_| quote.is_finite() && quote > 0.0)
        {
            tally.traded[0] += quote;
        }
    }

    /// Adds `quote` liquidated at `price`.
    pub(crate) fn liquidated(
        &mut self,
        now_us: UnixMicros,
        price: PriceQuotePerBase,
        quote: QuoteAmount,
    ) {
        if let Some(tally) = self
            .tally(now_us, price)
            .filter(|_| quote.is_finite() && quote > 0.0)
        {
            tally.liquidated[0] += quote;
        }
    }

    /// Moves to the epoch of `now_us` and keeps the memory within its
    /// capacity around `near`.
    fn forget(&mut self, now_us: UnixMicros, near: i64) {
        let epoch = now_us / self.epoch_us;
        let elapsed = self.epoch.map_or(0, |last| epoch.saturating_sub(last));
        if self.epoch.is_none_or(|last| epoch > last) {
            self.epoch = Some(epoch);
        }
        for _ in 0..elapsed.min(2) {
            for tally in self.tallies.values_mut() {
                tally.traded = [0.0, tally.traded[0]];
                tally.liquidated = [0.0, tally.liquidated[0]];
            }
        }
        if elapsed > 0 {
            self.tallies.retain(|_, tally| *tally != Tally::default());
        }
        while self.tallies.len() >= self.capacity.max(1) && !self.tallies.contains_key(&near) {
            let (lowest, highest) = (
                self.tallies.first_key_value(),
                self.tallies.last_key_value(),
            );
            let (Some((&low, _)), Some((&high, _))) = (lowest, highest) else {
                break;
            };
            let farthest = if near.abs_diff(low) >= near.abs_diff(high) {
                low
            } else {
                high
            };
            self.tallies.remove(&farthest);
        }
    }

    /// Remembers the displayed depth when a checkpoint is due.
    pub(crate) fn checkpoint(&mut self, now_us: UnixMicros, market: &MarketStateSnapshot) {
        let due = self
            .checkpoint_at_us
            .is_none_or(|last| now_us >= last.saturating_add(self.checkpoint_us));
        if due {
            self.checkpoint_at_us = Some(now_us);
            self.resting_then = resting(market, |price| self.index(price));
        }
    }

    /// Every band that displays depth or remembers notional, lowest first.
    pub(crate) fn bands(&self, market: &MarketStateSnapshot) -> Vec<PriceBand> {
        let mut resting = resting(market, |price| self.index(price));
        for band in self.tallies.keys() {
            resting.entry(*band).or_insert(0.0);
        }
        let edge = |band: i64| (band as f64 * self.log_ratio).exp();
        let bands = resting.into_iter().map(|(band, resting_quote)| {
            let tally = self.tallies.get(&band).copied().unwrap_or_default();
            let then = self.resting_then.get(&band).copied().unwrap_or(0.0);
            let persisted = resting_quote > 0.0 && self.checkpoint_at_us.is_some();
            PriceBand {
                low_price: edge(band),
                high_price: edge(band + 1),
                resting_quote,
                persistence: if persisted {
                    then.min(resting_quote) / resting_quote
                } else {
                    0.0
                },
                traded_quote: tally.traded[0] + tally.traded[1],
                liquidated_quote: tally.liquidated[0] + tally.liquidated[1],
                ..PriceBand::default()
            }
        });
        bands.collect()
    }

    #[cfg(test)]
    pub(crate) fn remembered(&self) -> usize {
        self.tallies.len()
    }
}
