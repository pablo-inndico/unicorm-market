//! Price bands with memory: what traded and what was liquidated at each
//! price, and how much of the displayed depth persisted.
//!
//! Bands are absolute: band `i` holds the prices in `[r^i, r^(i+1))` with
//! `r = 1 + band_width_bps / 10_000`, so a band does not move when the
//! midpoint does and notional can be accumulated in it.
//!
//! Traded and liquidated notional, and the visits that held or broke a
//! band (`visits`), are kept for `zones.memory_us` of exchange time, one
//! day by default, in the slots of `band_tally`, and then forgotten.
//! Persistence is the share of a band's displayed depth that was already
//! displayed at the last checkpoint, taken every `zones.valid_for_us`:
//! `min(then, now) / now`. Before the first checkpoint nothing is known
//! to have persisted and the share is zero.
//! Both rules are hypotheses of this host. Memory is `band_capacity`
//! bands; beyond it the band farthest from the newest trade is dropped.
use std::collections::BTreeMap;

use v2_entry_signals::PriceBand;
use v2_entry_signals::units::{DurationMicros, PriceQuotePerBase, QuoteAmount, UnixMicros};
use v2_operation_settings::OperationSnapshot;
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use crate::band_tally::{SLOTS, Tally};
use crate::plain::PressureRow;
use crate::pressure::Pressures;
use crate::visits::{Outcome, Visits};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BandMemory {
    log_ratio: f64,
    capacity: usize,
    epoch_us: DurationMicros,
    checkpoint_us: DurationMicros,
    epoch: Option<u64>,
    tallies: BTreeMap<i64, Tally>,
    visits: Visits,
    pressures: Pressures,
    checkpoint_at_us: Option<UnixMicros>,
    resting_then: BTreeMap<i64, QuoteAmount>,
    pulls: crate::pulled::Pulls,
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
            epoch_us: (keys.zones.memory_us / SLOTS as u64).max(1),
            checkpoint_us: keys.zones.valid_for_us.max(1),
            epoch: None,
            tallies: BTreeMap::new(),
            visits: Visits::new(keys.zones.min_hold_quote, keys.host.band_capacity),
            pressures: Pressures::new(keys.zones.min_hold_quote),
            checkpoint_at_us: None,
            resting_then: BTreeMap::new(),
            pulls: crate::pulled::Pulls::new(keys.level_map.pull_reach_bands),
        }
    }

    pub(crate) fn interrupt_book(&mut self) {
        self.checkpoint_at_us = None;
        self.resting_then.clear();
        self.pressures.interrupt();
        self.pulls.interrupt();
    }

    /// Reads, from a new book, the facing depth withdrawn near the price
    /// since the last one and keeps it in each band's day memory.
    pub(crate) fn pull_book(&mut self, now_us: UnixMicros, market: &MarketStateSnapshot) {
        let log_ratio = self.log_ratio;
        let index = |price: f64| {
            let position = (price.ln() / log_ratio).floor();
            (price.is_finite() && price > 0.0 && position.is_finite()).then_some(position as i64)
        };
        for (band, pulled) in self.pulls.book(market, index) {
            if let Some(tally) = self.tallies.get_mut(&band) {
                tally.now().pulled += pulled;
            } else {
                self.forget(now_us, band);
                self.tallies.entry(band).or_default().now().pulled += pulled;
            }
        }
    }

    fn edge(&self, band: i64) -> PriceQuotePerBase {
        (band as f64 * self.log_ratio).exp()
    }

    /// Reads, from a new book, the depth the visit in course is hitting:
    /// the asks of its band when buyers push up, the bids when sellers
    /// push down, in quote units.
    pub(crate) fn pressure_book(&mut self, market: &MarketStateSnapshot) {
        let Some((band, from)) = self.pressures.wanted() else {
            return;
        };
        let (low, high) = (self.edge(band), self.edge(band + 1));
        let side = if from > 0 { &market.asks } else { &market.bids };
        let depth = side
            .iter()
            .filter(|level| level.price >= low && level.price < high)
            .map(|level| level.price * level.quantity)
            .filter(|amount| amount.is_finite())
            .sum();
        self.pressures.depth(depth);
    }

    /// The pressure on the band the price is visiting, at `now_us`.
    pub(crate) fn pressure(&self, now_us: UnixMicros) -> Option<PressureRow> {
        let reading = self.pressures.reading(now_us)?;
        Some(PressureRow {
            low_price: self.edge(reading.band),
            high_price: self.edge(reading.band + 1),
            from: reading.from,
            elapsed_us: reading.elapsed_us,
            pushed_quote: reading.pushed_quote,
            push_rate: reading.push_rate,
            depth_quote: reading.depth_quote,
            refill_ratio: reading.refill_ratio,
        })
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
            tally.now().traded += quote;
        }
    }

    /// One aggressor trade of `quote` at `price`, for the visits.
    pub(crate) fn pushed(
        &mut self,
        now_us: UnixMicros,
        price: PriceQuotePerBase,
        quote: QuoteAmount,
        buyer: bool,
    ) {
        let Some(band) = self.index(price) else {
            return;
        };
        self.forget(now_us, band);
        self.pulls.traded(band, quote);
        let ended = self.pressures.trade(now_us, band, buyer, quote);
        if let Some((band, replaced)) = ended.and_then(|ended| Some((ended.band, ended.replaced?)))
        {
            let slot = self.tallies.entry(band).or_default().now();
            slot.refilled += replaced;
            slot.refill_visits = slot.refill_visits.saturating_add(1);
        }
        for outcome in self.visits.trade(band, buyer, quote) {
            match outcome {
                Outcome::Held { band, absorbed } => {
                    let slot = self.tallies.entry(band).or_default().now();
                    slot.held = slot.held.saturating_add(1);
                    slot.absorbed += absorbed;
                }
                // A band nothing is remembered of has no strength to lose.
                Outcome::Broken { band } => {
                    if let Some(tally) = self.tallies.get_mut(&band) {
                        tally.now().broken = tally.now().broken.saturating_add(1);
                    }
                }
            }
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
            tally.now().liquidated += quote;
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
        for _ in 0..elapsed.min(SLOTS as u64) {
            self.tallies.values_mut().for_each(Tally::roll);
        }
        if elapsed > 0 {
            self.tallies.retain(|_, tally| !tally.is_empty());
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
            let day = self.tallies.get(&band).map(Tally::sum).unwrap_or_default();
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
                traded_quote: day.traded,
                liquidated_quote: day.liquidated,
                held: day.held,
                broken: day.broken,
                absorbed_quote: day.absorbed,
                refilled: day.refilled,
                refill_visits: day.refill_visits,
                pulled_quote: day.pulled,
            }
        });
        bands.collect()
    }

    #[cfg(test)]
    pub(crate) fn remembered(&self) -> usize {
        self.tallies.len()
    }
}
