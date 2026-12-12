//! A resting entry at the touch, measured next to the taker entry.
//! MEASUREMENT ONLY: nothing here opens, sizes or vetoes a position.
//!
//! Definition: for every candidate with barriers, a limit order is
//! imagined resting at the touch of its side when the candidate is
//! stated: the best bid for a long, the best ask for a short. It counts
//! as FILLED only when an aggressor trade prints THROUGH its price by at
//! least `passive.tick_quote` (at or below `bid - tick` for a long, at or
//! above `ask + tick` for a short) within `passive.timeout_us`; a print
//! at the price itself is not enough, because the queue ahead is unknown.
//! Otherwise it is recorded as NOT FILLED. A filled order is followed as
//! a virtual path from its own price with the barriers of the candidate.
//! Costs: the entry pays `execution.maker_fee_bps` and crosses no spread;
//! the taker variant pays the taker fee and half the spread.
//! Rationale: the fill rule is the conservative one of the queue-blind
//! backtest, Harris (2003), "Trading and Exchanges", ch. 4, on limit
//! orders that fill when the market moves through them, which is also
//! when they are adversely selected. Timeout and tick are hypotheses.
//! Memory: at most `capacity` orders waiting and as many paths followed.
use std::collections::VecDeque;

use v2_entry_signals::{Direction, PathOutcome, VirtualPath};
use v2_runtime_core::{BasisPoints, DurationMicros, PriceQuotePerBase, UnixMicros};

use crate::Source;

/// What a candidate asks of its resting variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassiveOrder {
    pub source: Source,
    pub side: Direction,
    pub placed_at_us: UnixMicros,
    /// The touch the order rests at.
    pub limit_price: PriceQuotePerBase,
    pub target_bps: BasisPoints,
    pub stop_bps: BasisPoints,
}

/// How the resting variant of a candidate ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassiveResolved {
    /// Observation clock when this outcome became known.
    pub resolved_at_us: UnixMicros,
    pub order: PassiveOrder,
    /// When the market traded through the order; `None` is NOT FILLED.
    pub filled_at_us: Option<UnixMicros>,
    /// The path from the fill; `None` when not filled.
    pub outcome: Option<PathOutcome>,
}

/// Timeout, tick and the limits of the paths, from settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassiveKeys {
    pub timeout_us: DurationMicros,
    pub tick_quote: PriceQuotePerBase,
    pub horizon_us: DurationMicros,
    pub max_gap_us: DurationMicros,
    pub capacity: usize,
}

/// Resting orders waiting for a fill and the paths of those filled.
#[derive(Clone, Debug)]
pub struct PassiveBook {
    keys: PassiveKeys,
    waiting: VecDeque<PassiveOrder>,
    filled: VecDeque<(PassiveOrder, UnixMicros, VirtualPath)>,
}

impl PassiveBook {
    #[must_use]
    pub fn new(keys: PassiveKeys) -> Self {
        Self {
            keys,
            waiting: VecDeque::new(),
            filled: VecDeque::new(),
        }
    }

    /// Rests `order`. Beyond the capacity the oldest waiting order is
    /// dropped unrecorded.
    pub fn place(&mut self, order: PassiveOrder) {
        if self.waiting.len() >= self.keys.capacity.max(1) {
            self.waiting.pop_front();
        }
        self.waiting.push_back(order);
    }

    /// One aggressor trade at `price`: fills every waiting order it
    /// traded through.
    pub fn traded(&mut self, now_us: UnixMicros, price: PriceQuotePerBase) {
        let keys = self.keys;
        // One tick, less the rounding of a price that is a sum of ticks.
        let tick = keys.tick_quote * (1.0 - 1e-9);
        let through = |order: &PassiveOrder| match order.side {
            Direction::Up => order.limit_price - price >= tick,
            Direction::Down => price - order.limit_price >= tick,
        };
        let in_time = |order: &PassiveOrder| {
            now_us >= order.placed_at_us
                && now_us <= order.placed_at_us.saturating_add(keys.timeout_us)
        };
        let mut still = VecDeque::with_capacity(self.waiting.len());
        for order in self.waiting.drain(..) {
            if !(price.is_finite() && in_time(&order) && through(&order)) {
                still.push_back(order);
                continue;
            }
            let path = VirtualPath::open(
                order.side,
                order.limit_price,
                order.target_bps,
                order.stop_bps,
                now_us,
                keys.horizon_us,
                keys.max_gap_us,
            );
            if self.filled.len() >= keys.capacity.max(1) {
                self.filled.pop_front();
            }
            self.filled.push_back((order, now_us, path));
        }
        self.waiting = still;
    }

    /// One midpoint at `now_us`: the orders that timed out and the
    /// filled paths that ended on it, oldest first.
    pub fn observe(&mut self, now_us: UnixMicros, mid: PriceQuotePerBase) -> Vec<PassiveResolved> {
        self.advance(now_us, Some(mid))
    }

    /// Age outstanding observations without using a price while the source is blind.
    pub fn advance(
        &mut self,
        now_us: UnixMicros,
        mid: Option<PriceQuotePerBase>,
    ) -> Vec<PassiveResolved> {
        let mut ended = Vec::new();
        let timeout_us = self.keys.timeout_us;
        self.waiting.retain(|order| {
            let waits = now_us <= order.placed_at_us.saturating_add(timeout_us);
            if !waits {
                ended.push(PassiveResolved {
                    resolved_at_us: now_us,
                    order: *order,
                    filled_at_us: None,
                    outcome: if mid.is_none() {
                        Some(PathOutcome::Censored)
                    } else {
                        None
                    },
                });
            }
            waits
        });
        self.filled.retain_mut(|(order, filled_at_us, path)| {
            let outcome = match mid {
                Some(price) => path.observe(now_us, price),
                None => path.blind_at(now_us),
            };
            let Some(outcome) = outcome else {
                return true;
            };
            ended.push(PassiveResolved {
                resolved_at_us: now_us,
                order: *order,
                filled_at_us: Some(*filled_at_us),
                outcome: Some(outcome),
            });
            false
        });
        ended
    }

    /// Retire both resting orders and filled paths across a book reconstruction.
    pub fn interrupt(&mut self, now: UnixMicros) -> Vec<PassiveResolved> {
        let waiting = self.waiting.drain(..).map(|order| (order, None));
        let filled = self
            .filled
            .drain(..)
            .map(|(order, at, _)| (order, Some(at)));
        waiting
            .chain(filled)
            .map(|(order, filled_at_us)| PassiveResolved {
                order,
                filled_at_us,
                resolved_at_us: now,
                outcome: Some(PathOutcome::Censored),
            })
            .collect()
    }
    /// Orders waiting and paths followed.
    #[must_use]
    pub fn open(&self) -> (usize, usize) {
        (self.waiting.len(), self.filled.len())
    }
}

#[cfg(test)]
#[path = "passive_spec.rs"]
mod spec;
