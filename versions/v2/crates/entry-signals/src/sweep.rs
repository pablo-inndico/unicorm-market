//! Sweeps: one-sided aggressor bursts that walk through several prices.
//!
//! Definition: within a 500 ms window, aggressor trades of one side that
//! execute at three or more distinct prices, move the traded price by at
//! least one basis point in their own direction and carry at least 80 % of
//! the aggressor quantity of the window.
//! Formula: `range_bps = sign x (extreme - first) / first x 10^4` over the
//! dominant side's trades; `share = q_side / q_total`.
//! Source: orders that walk the book and their price impact, Hautsch and
//! Huang (2012), "The Market Impact of a Limit Order", Journal of Economic
//! Dynamics and Control 36(4); aggressor classification from the venue's
//! public aggregated trades.
//! Hypothesis: a sweep is informed or forced flow and the move continues.
//! The opposite (liquidity exhaustion and reversal) is equally plausible, so
//! the direction is decided by evidence: first-passage frequencies of the
//! `Up`/`Down` candidates this detector emits.
//! Parameters: the figures above are the defaults of `SweepSettings`; the
//! values in force come from the operation settings snapshot.
use crate::Direction;
use std::collections::VecDeque;
use v2_operation_settings::SweepSettings;

/// A detected sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepReading {
    pub direction: Direction,
    pub range_bps: f64,
    /// Aggressor quantity of the sweeping side, in base units.
    pub quantity: f64,
    pub share: f64,
    /// Distinct prices the sweeping side traded at.
    pub prices: usize,
}

/// Aggressor trades of the last window.
#[derive(Clone, Debug)]
pub struct SweepDetector {
    settings: SweepSettings,
    trades: VecDeque<(u64, Direction, f64, f64)>,
}

impl SweepDetector {
    pub fn new(settings: &SweepSettings) -> Self {
        Self {
            settings: *settings,
            trades: VecDeque::new(),
        }
    }
    /// Offers one aggressor trade: `Up` is an aggressive buy.
    pub fn push(&mut self, now_us: u64, aggressor: Direction, price: f64, quantity: f64) {
        if price.is_finite() && price > 0.0 && quantity.is_finite() && quantity > 0.0 {
            self.trades.push_back((now_us, aggressor, price, quantity));
        }
    }
    pub fn reset(&mut self) {
        self.trades.clear();
    }
    /// The sweep in the current window, if there is one.
    pub fn reading(&mut self, now_us: u64) -> Option<SweepReading> {
        let (settings, window_us) = (self.settings, self.settings.window_ms * 1_000);
        while self
            .trades
            .front()
            .is_some_and(|(at, ..)| at.saturating_add(window_us) < now_us)
        {
            self.trades.pop_front();
        }
        let quantity_of = |side: Direction| -> f64 {
            let of_side = self.trades.iter().filter(|trade| trade.1 == side);
            of_side.map(|trade| trade.3).sum()
        };
        let (up, down) = (quantity_of(Direction::Up), quantity_of(Direction::Down));
        let (direction, quantity) = if up >= down {
            (Direction::Up, up)
        } else {
            (Direction::Down, down)
        };
        let share = quantity / (up + down);
        let mut side = self.trades.iter().filter(|trade| trade.1 == direction);
        let first = side.next()?.2;
        let (mut extreme, mut prices, mut last) = (first, 1, first);
        for &(_, _, price, _) in side {
            // Consecutive fills at one price are one level, not several.
            if price != last {
                prices += 1;
                last = price;
            }
            if direction.sign() * (price - extreme) > 0.0 {
                extreme = price;
            }
        }
        let range_bps = direction.sign() * (extreme - first) / first * 10_000.0;
        let is_sweep = range_bps >= settings.min_range_bps
            && prices >= settings.min_prices
            && share >= settings.min_share;
        is_sweep.then_some(SweepReading {
            direction,
            range_bps,
            quantity,
            share,
            prices,
        })
    }
}
