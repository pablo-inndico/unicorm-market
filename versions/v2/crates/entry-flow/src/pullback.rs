//! Entry on a pullback the support absorbs. MEASUREMENT ONLY.
//!
//! Definition: under `pullback.enabled`, an instant whose thesis names a
//! side the context contradicts (`ThesisContextConflict`) opens an
//! intention on the context's side `d`, the opposite of the thesis, for
//! `pullback.wait_us`. The thesis is then read as a pullback inside the
//! context's move. A later instant that reads a strong push against `d`
//! (from `-d`) on the band the price visits ends it (strong: at or above the `pullback.push_quantile` of
//! the push rates of the last `pullback.rate_window_us`, not a multiple
//! of their median, which nearly every push cleared):
//! - the band refills at least `pullback.absorb_refill`: the support (or
//!   resistance, for a short) absorbed the pullback; entry `d`, unless
//!   the wall ahead absorbed a larger strong push toward `d` within
//!   `pullback.ahead_window_us`: then the wall ahead is the stronger
//!   one and the intention keeps waiting;
//! - the band is pulled (refill below zero): the pullback is breaking the
//!   support; no entry.
//!
//! Without such a push before the deadline the intention lapses. Each
//! entry is followed for an hour (`followup`, as a wall entry with
//! trigger `pullback`) and may open the shadow position
//! (`supervisor.from_pullback`); none is offered to Risk.
//! Source: liquidity that refills under aggressive flow holds the price
//! (Bouchaud, Bonart, Donier and Gould, 2018, "Trades, quotes and
//! prices", ch. 18); the context's pieces already carry trend, CVD, flow
//! persistence, open interest, liquidations and the spot lead.
//! Hypothesis: on 2026-12-14 19:30-19:50 Madrid the ~3.5-minute thesis
//! read each dip of a rise as a fall while the context read the rise;
//! entering with the context at those contradictions made +3.5 bps at 15
//! minutes (8 of 13), before waiting for any absorption.
//! Validation: unit tests; the follow-ups of the shadow run.
use std::collections::VecDeque;

use v2_operation_settings::PullbackSettings;
use v2_runtime_core::UnixMicros;

use crate::record::Instant;
use crate::{Direction, WallEntry, WallOutcome, WallTrigger};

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

/// The open pullback intention and the recent push rates.
#[derive(Clone, Debug)]
pub struct PullbackWatch {
    keys: PullbackSettings,
    open: Option<(Direction, UnixMicros)>,
    rates: VecDeque<(UnixMicros, f64)>,
    /// Strong pushes a band absorbed: when, from which side, how fast.
    absorbed: VecDeque<(UnixMicros, i64, f64)>,
    /// The wall ahead read at the last entry, quote per second.
    last_ahead: f64,
}

impl PullbackWatch {
    #[must_use]
    pub const fn new(keys: PullbackSettings) -> Self {
        Self {
            keys,
            open: None,
            rates: VecDeque::new(),
            absorbed: VecDeque::new(),
            last_ahead: 0.0,
        }
    }

    /// The largest push the wall ahead absorbed in its window, read at
    /// the last entry, quote per second (zero for none).
    #[must_use]
    pub const fn last_ahead(&self) -> f64 {
        self.last_ahead
    }

    /// The open intention: the context's side and since when.
    #[must_use]
    pub const fn open(&self) -> Option<(Direction, UnixMicros)> {
        self.open
    }

    fn strong(&mut self, instant: &Instant) -> Option<v2_direction_host::PressureRow> {
        let now = instant.at_us;
        let horizon = now.saturating_sub(self.keys.rate_window_us);
        while self.rates.front().is_some_and(|(at, _)| *at < horizon) {
            self.rates.pop_front();
        }
        let push = instant.push.filter(|push| push.push_rate.is_finite())?;
        let mut rates: Vec<f64> = self.rates.iter().map(|(_, rate)| *rate).collect();
        self.rates.push_back((now, push.push_rate));
        rates.sort_by(f64::total_cmp);
        let index = (self.keys.push_quantile * (rates.len().checked_sub(1)?) as f64).floor();
        let bar = *rates.get(index as usize)?;
        (push.push_rate >= bar).then_some(push)
    }

    /// The largest strong push from `from` a band absorbed since `since`.
    fn absorbed_from(&self, from: i64, since: UnixMicros) -> f64 {
        self.absorbed
            .iter()
            .filter(|(at, side, _)| *at >= since && *side == from)
            .map(|(_, _, rate)| *rate)
            .fold(0.0, f64::max)
    }

    /// One instant: opens an intention on a contradicted thesis, and ends
    /// the open one on a strong pullback the band decides.
    pub fn observe(&mut self, instant: &Instant) -> Option<WallEntry> {
        let now = instant.at_us;
        let strong = self.strong(instant);
        let ahead_since = now.saturating_sub(self.keys.ahead_window_us);
        while self
            .absorbed
            .front()
            .is_some_and(|(at, _, _)| *at < ahead_since)
        {
            self.absorbed.pop_front();
        }
        let ahead = self
            .open
            .map(|(side, _)| self.absorbed_from(sign(side), ahead_since));
        if let Some(push) = strong.filter(|push| {
            push.refill_ratio
                .is_some_and(|refill| refill >= self.keys.absorb_refill)
        }) {
            self.absorbed.push_back((now, push.from, push.push_rate));
        }
        if self
            .open
            .is_some_and(|(_, since)| now > since.saturating_add(self.keys.wait_us))
        {
            self.open = None;
        }
        let (side, since) = match self.open {
            Some(open) if now > open.1 => open,
            Some(_) => return None,
            None => {
                if let (true, None, Some(thesis)) =
                    (self.keys.enabled, instant.side, instant.thesis)
                {
                    self.open = Some((opposite(thesis), now));
                }
                return None;
            }
        };
        let push = strong.filter(|push| push.from == -sign(side))?;
        let refill = push.refill_ratio?;
        if refill < 0.0 {
            self.open = None;
            return None;
        }
        if refill < self.keys.absorb_refill || ahead.is_some_and(|rate| rate > push.push_rate) {
            return None;
        }
        self.open = None;
        self.last_ahead = ahead.unwrap_or(0.0);
        Some(WallEntry {
            trigger: WallTrigger::Pullback,
            intended: side,
            entry: side,
            outcome: WallOutcome::Absorbs,
            waited_us: now - since,
        })
    }
}

#[cfg(test)]
#[path = "pullback_spec.rs"]
mod spec;
