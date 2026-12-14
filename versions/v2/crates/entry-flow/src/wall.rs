//! Waiting at the wall: a fusion side is an intention, not an entry.
//! MEASUREMENT ONLY.
//!
//! Definition: under `wall.enabled`, a fusion candidate of side `d` opens
//! an intention for `wall.wait_us`. Every later instant that reads a push
//! from side `d` into the band the price visits with a rate of at least
//! `wall.push_multiple` times the median push rate of the last
//! `wall.rate_window_us` ends it:
//! - the band gives way (refill ratio below zero: orders were pulled) and
//!   the entry is `d`, the continuation;
//! - the band absorbs (refill ratio at least `wall.absorb_refill`: it put
//!   back at least what was taken) and the entry is `-d`, the reversal.
//! Without such a push before the deadline the intention lapses. Each
//! entry is followed for an hour like a proposal (`followup`); none is
//! offered to Risk.
//! Sources: a resting wall that refills against aggressive flow reveals
//! hidden liquidity and tends to turn the price (Bouchaud, Bonart, Donier
//! and Gould, 2018, "Trades, quotes and prices", ch. 10 and 18); a book
//! withdrawn ahead of the flow lets it run (Cont, Kukanov and Stoikov,
//! 2014, "The price impact of order book events").
//! Hypothesis: over about 70 fusion intentions of 2026-12-13/14, entering
//! against a band that absorbed a strong push within five minutes made
//! +4.5 bps at 60 minutes (12 of 17 right) where entering at once made
//! -7.8 on the same cases; entering with a band that gave way did no better
//! than entering at once. In-sample, a handful of episodes.
//! Validation: the shadow runs compare the three, at 15 and 60 minutes.
use std::collections::VecDeque;

use v2_operation_settings::WallSettings;
use v2_runtime_core::UnixMicros;

use crate::Direction;
use crate::record::Instant;

/// How an intention ended in an entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WallOutcome {
    /// The band was pulled: entry with the intention.
    Gives,
    /// The band refilled: entry against the intention.
    Absorbs,
}

/// One intention that ended in an entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallEntry {
    pub intended: Direction,
    pub entry: Direction,
    pub outcome: WallOutcome,
    /// Time from the intention to the push that ended it.
    pub waited_us: u64,
}

const fn sign(direction: Direction) -> i64 {
    match direction {
        Direction::Up => 1,
        Direction::Down => -1,
    }
}

const fn opposite(direction: Direction) -> Direction {
    match direction {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
    }
}

/// Open intentions, at most one per side, and the recent push rates.
#[derive(Clone, Debug)]
pub struct WallWatch {
    keys: WallSettings,
    open: [Option<UnixMicros>; 2],
    rates: VecDeque<(UnixMicros, f64)>,
}

impl WallWatch {
    #[must_use]
    pub fn new(keys: WallSettings) -> Self {
        Self {
            keys,
            open: [None; 2],
            rates: VecDeque::new(),
        }
    }

    /// Opens an intention of `side` at `at_us` unless one is open.
    pub fn intend(&mut self, side: Direction, at_us: UnixMicros) {
        if self.keys.enabled {
            let slot = &mut self.open[usize::from(side == Direction::Down)];
            slot.get_or_insert(at_us);
        }
    }

    fn median(&self) -> Option<f64> {
        let mut rates: Vec<f64> = self.rates.iter().map(|(_, rate)| *rate).collect();
        if rates.is_empty() {
            return None;
        }
        rates.sort_by(f64::total_cmp);
        Some(rates[rates.len() / 2])
    }

    /// One instant: notes its push and ends the intentions it decides.
    pub fn observe(&mut self, instant: &Instant) -> Vec<WallEntry> {
        let now = instant.at_us;
        let horizon = now.saturating_sub(self.keys.rate_window_us);
        while self.rates.front().is_some_and(|(at, _)| *at < horizon) {
            self.rates.pop_front();
        }
        let push = instant.push.filter(|push| push.push_rate.is_finite());
        let median = self.median();
        if let Some(push) = push {
            self.rates.push_back((now, push.push_rate));
        }
        let mut entries = Vec::new();
        for intended in [Direction::Up, Direction::Down] {
            let slot = &mut self.open[usize::from(intended == Direction::Down)];
            let Some(since) = *slot else { continue };
            if now > since.saturating_add(self.keys.wait_us) {
                *slot = None;
                continue;
            }
            let strong = |rate: f64| median.is_some_and(|m| rate >= self.keys.push_multiple * m);
            let Some(refill) = push
                .filter(|push| push.from == sign(intended) && strong(push.push_rate) && now > since)
                .and_then(|push| push.refill_ratio)
            else {
                continue;
            };
            let outcome = if refill < 0.0 {
                WallOutcome::Gives
            } else if refill >= self.keys.absorb_refill {
                WallOutcome::Absorbs
            } else {
                continue;
            };
            *slot = None;
            entries.push(WallEntry {
                intended,
                entry: match outcome {
                    WallOutcome::Gives => intended,
                    WallOutcome::Absorbs => opposite(intended),
                },
                outcome,
                waited_us: now - since,
            });
        }
        entries
    }
}
