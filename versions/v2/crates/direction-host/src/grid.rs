//! The sample grid: running totals and levels of the market, closed at
//! fixed steps of the exchange clock and kept for a bounded time.
//!
//! Every windowed reading of the host is a difference of two samples, so
//! one bounded structure serves every window of the horizon ladder. A
//! sample stamped at a step boundary holds the state as it stood just
//! before the first event at or after that boundary; the resolution of
//! any window is therefore one step. Totals only grow; levels are the
//! last value seen. Memory is `capacity` samples, never more.
use std::collections::VecDeque;

use v2_entry_signals::units::{
    BaseQuantity, BasisPoints, DurationMicros, PriceQuotePerBase, QuoteAmount, UnixMicros,
};

/// The book as last seen: midpoint, spread and displayed depth per side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookLevels {
    pub mid: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    pub bid_depth_base: BaseQuantity,
    pub ask_depth_base: BaseQuantity,
}

/// Aggressor volume since the grid started, per side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowTotals {
    pub buy_base: BaseQuantity,
    pub sell_base: BaseQuantity,
    pub buy_quote: QuoteAmount,
    pub sell_quote: QuoteAmount,
}

/// What the grid keeps beside the perpetual's own book and flow:
/// liquidated notional since it started, by order side, and the spot
/// midpoint as last seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beside {
    pub forced_buy_quote: QuoteAmount,
    pub forced_sell_quote: QuoteAmount,
    pub spot_mid: Option<PriceQuotePerBase>,
}

/// The state of the market at one instant of the exchange clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub at_us: UnixMicros,
    pub book: Option<BookLevels>,
    pub flow: FlowTotals,
    pub open_interest_base: Option<BaseQuantity>,
    pub beside: Beside,
}

/// Whether the grid took an event time or refused it as too old.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Clock {
    Taken,
    /// Older than the newest closed step: the state it would change is
    /// already frozen in a sample.
    Late,
}

/// Bounded samples at a fixed step of the exchange clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    step_us: DurationMicros,
    capacity: usize,
    samples: VecDeque<Sample>,
    /// Step index of the newest event taken.
    open_step: Option<u64>,
    live: Sample,
}

impl Grid {
    /// A grid of `capacity` samples every `step_us`; both are at least 1.
    #[must_use]
    pub fn new(step_us: DurationMicros, capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            step_us: step_us.max(1),
            capacity,
            samples: VecDeque::with_capacity(capacity),
            open_step: None,
            live: Sample {
                at_us: 0,
                book: None,
                flow: FlowTotals::default(),
                open_interest_base: None,
                beside: Beside::default(),
            },
        }
    }

    /// Moves the clock to `now_us`. Crossing into a later step first
    /// closes a sample at that step's boundary with the state as it
    /// stands. A time before the open step is refused.
    pub fn roll(&mut self, now_us: UnixMicros) -> Clock {
        let step = now_us / self.step_us;
        match self.open_step {
            Some(open) if step < open => return Clock::Late,
            Some(open) if step == open => return Clock::Taken,
            Some(_) => {
                if self.samples.len() == self.capacity {
                    self.samples.pop_front();
                }
                let boundary_us = step.saturating_mul(self.step_us);
                self.samples.push_back(self.now(boundary_us));
            }
            None => {}
        }
        self.open_step = Some(step);
        Clock::Taken
    }

    /// Adds one aggressor trade to the running totals.
    pub fn add_trade(&mut self, buyer: bool, price: PriceQuotePerBase, quantity: BaseQuantity) {
        let flow = &mut self.live.flow;
        if buyer {
            flow.buy_base += quantity;
            flow.buy_quote += price * quantity;
        } else {
            flow.sell_base += quantity;
            flow.sell_quote += price * quantity;
        }
    }

    /// Replaces the book levels; `None` when the book is not usable.
    pub fn set_book(&mut self, book: Option<BookLevels>) {
        self.live.book = book;
    }

    pub fn set_open_interest(&mut self, open_interest_base: BaseQuantity) {
        self.live.open_interest_base = Some(open_interest_base);
    }

    /// Adds the notional of one liquidation order to its side's total.
    pub fn add_liquidation(&mut self, buyer: bool, quote: QuoteAmount) {
        if buyer {
            self.live.beside.forced_buy_quote += quote;
        } else {
            self.live.beside.forced_sell_quote += quote;
        }
    }

    /// Replaces the spot midpoint; `None` when spot has no usable quote.
    pub fn set_spot_mid(&mut self, mid: Option<PriceQuotePerBase>) {
        self.live.beside.spot_mid = mid;
    }

    /// The state as it stands, stamped `now_us`.
    #[must_use]
    pub fn now(&self, now_us: UnixMicros) -> Sample {
        Sample {
            at_us: now_us,
            ..self.live
        }
    }

    /// The newest closed sample at or before `at_us`.
    #[must_use]
    pub fn at(&self, at_us: UnixMicros) -> Option<Sample> {
        let later = self.samples.partition_point(|sample| sample.at_us <= at_us);
        later
            .checked_sub(1)
            .and_then(|index| self.samples.get(index))
            .copied()
    }

    /// The window of `window_us` ending at the newest step boundary at or
    /// before `now_us`, as `parts + 1` closed samples evenly spaced in
    /// time, oldest first. Ending on a boundary keeps every part the same
    /// length; the cost is a lag of less than one step. `None` while the
    /// grid does not reach the window's start.
    #[must_use]
    pub fn series(
        &self,
        now_us: UnixMicros,
        window_us: DurationMicros,
        parts: usize,
    ) -> Option<Vec<Sample>> {
        let parts_u64 = u64::try_from(parts).ok().filter(|parts| *parts > 0)?;
        let end = self.at(now_us)?;
        let start_us = end.at_us.checked_sub(window_us)?;
        let mut series = Vec::with_capacity(parts + 1);
        for part in 0..parts_u64 {
            let offset_us = window_us / parts_u64 * part;
            series.push(self.at(start_us + offset_us)?);
        }
        series.push(end);
        Some(series)
    }

    /// The book mids of the `window_us` ending at `now_us`, oldest first,
    /// exactly one per step, so a position is a time. A step without a
    /// book, or that the grid never rolled through, holds the mid before
    /// it (the first known one at the start). `None` when fewer than
    /// `min_coverage` of the steps have their own book or the grid does
    /// not reach the window's start.
    #[must_use]
    pub fn mids(
        &self,
        now_us: UnixMicros,
        window_us: DurationMicros,
        min_coverage: f64,
    ) -> Option<Vec<PriceQuotePerBase>> {
        let end = self.at(now_us)?;
        let start_us = end.at_us.checked_sub(window_us)?;
        if self.samples.front()?.at_us > start_us {
            return None;
        }
        let step = self.step_us.max(1);
        let expected = usize::try_from(window_us / step).ok()?;
        let mut slots: Vec<Option<f64>> = vec![None; expected];
        let first = self
            .samples
            .partition_point(|sample| sample.at_us <= start_us);
        for sample in self.samples.range(first..) {
            if sample.at_us > end.at_us {
                break;
            }
            let index = usize::try_from((sample.at_us - start_us).div_ceil(step)).ok()?;
            if let (Some(slot), Some(book)) = (
                index.checked_sub(1).and_then(|i| slots.get_mut(i)),
                sample.book,
            ) {
                *slot = Some(book.mid);
            }
        }
        let seen = slots.iter().flatten().count();
        if (seen as f64) < min_coverage * expected as f64 || seen == 0 {
            return None;
        }
        let mut held = slots.iter().flatten().next().copied()?;
        Some(
            slots
                .into_iter()
                .map(|slot| {
                    held = slot.unwrap_or(held);
                    held
                })
                .collect(),
        )
    }

    /// The two ends of the window of `window_us` ending at `now_us`.
    #[must_use]
    pub fn span(&self, now_us: UnixMicros, window_us: DurationMicros) -> Option<(Sample, Sample)> {
        let ends = self.series(now_us, window_us, 1)?;
        Some((*ends.first()?, *ends.last()?))
    }

    /// The newest closed sample.
    #[must_use]
    pub fn newest(&self) -> Option<Sample> {
        self.samples.back().copied()
    }

    /// Closed samples held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    #[must_use]
    pub const fn step_us(&self) -> DurationMicros {
        self.step_us
    }

    /// Closed samples, oldest first.
    pub(crate) fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.samples.iter()
    }

    /// Refills an empty grid with `samples`, oldest first, keeping the
    /// newest `capacity`. The running totals go on from the newest one;
    /// the book and the spot quote are unknown until seen again.
    pub(crate) fn resume(&mut self, samples: impl IntoIterator<Item = Sample>) {
        for sample in samples {
            if self
                .samples
                .back()
                .is_some_and(|last| last.at_us >= sample.at_us)
            {
                continue;
            }
            if self.samples.len() == self.capacity {
                self.samples.pop_front();
            }
            self.samples.push_back(sample);
        }
        if let Some(newest) = self.samples.back() {
            self.live = Sample {
                book: None,
                beside: Beside {
                    spot_mid: None,
                    ..newest.beside
                },
                ..*newest
            };
        }
    }
}
