//! The resolved history of past candidates, per source and side.
//!
//! Walk-forward first-passage frequencies: every candidate, of the fusion
//! and of the clock control, is followed on the midpoint as a virtual
//! path with its own barriers; only paths that already ended are counted.
//! Only outcomes that ended within `history.memory_us` of exchange time
//! are counted, one day at most: the frequencies speak of today and
//! feed the risk veto alone, never the side.
//! A probability is stated from `calibration.min_samples` resolved
//! outcomes on, over the most recent `calibration.capacity`: the minimum
//! sample rule of the signal shadow, whose `Calibration` this ports
//! without the context buckets (that crate links the venue adapter and
//! SQLite and cannot be depended on).
use std::collections::VecDeque;

use v2_entry_signals::{
    Direction, FirstPassageEstimate, FirstPassageSample, PathOutcome, VirtualPath,
};
use v2_operation_settings::CalibrationSettings;
use v2_runtime_core::{PriceQuotePerBase, UnixMicros};

/// Who proposed a candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    /// The fusion of the direction layer.
    Fusion,
    /// The clock control: a side by the parity of the period, blind to
    /// the market.
    Clock,
    /// A fusion candidate that is a rebound from a channel edge. Its
    /// paths are counted apart, so Entry Risk judges a rebound by the
    /// frequencies rebounds reached, not by those of the other fusion
    /// candidates. The candidate itself is still recorded as `Fusion`.
    Rebound,
}

const fn slot(source: Source, side: Direction) -> usize {
    let source = match source {
        Source::Fusion => 0,
        Source::Clock => 2,
        Source::Rebound => 4,
    };
    match side {
        Direction::Up => source,
        Direction::Down => source + 1,
    }
}

/// A path that ended, with who proposed it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub source: Source,
    pub side: Direction,
    pub opened_at_us: UnixMicros,
    /// Exchange-clock instant when the outcome became observable.
    pub resolved_at_us: UnixMicros,
    pub outcome: PathOutcome,
}

/// Open virtual paths and the outcomes of those that ended.
#[derive(Clone, Debug)]
pub struct History {
    settings: CalibrationSettings,
    memory_us: u64,
    /// Counted outcomes per source and side with the exchange time each
    /// ended at, oldest first.
    ended: [VecDeque<(UnixMicros, PathOutcome)>; 6],
    open: VecDeque<(Source, Direction, UnixMicros, VirtualPath)>,
}

impl History {
    #[must_use]
    pub fn new(settings: &CalibrationSettings, memory_us: u64) -> Self {
        Self {
            settings: *settings,
            memory_us,
            ended: Default::default(),
            open: VecDeque::new(),
        }
    }

    /// Follows the path of a candidate opened at `opened_at_us`. At most
    /// `calibration.capacity` paths are followed; the oldest is dropped
    /// unresolved, never counted.
    pub fn follow(
        &mut self,
        source: Source,
        side: Direction,
        opened_at_us: UnixMicros,
        path: VirtualPath,
    ) {
        if self.open.len() >= self.settings.capacity {
            self.open.pop_front();
        }
        self.open.push_back((source, side, opened_at_us, path));
    }

    /// Censor every unresolved path when the canonical book lineage breaks.
    pub fn interrupt(&mut self, now: UnixMicros) -> Vec<Resolved> {
        self.open
            .drain(..)
            .map(|(source, side, opened_at_us, _)| Resolved {
                source,
                side,
                opened_at_us,
                resolved_at_us: now,
                outcome: PathOutcome::Censored,
            })
            .collect()
    }
    /// Offers a midpoint to every open path; those that end on it are
    /// counted and returned, oldest first.
    pub fn observe(&mut self, now_us: UnixMicros, mid: PriceQuotePerBase) -> Vec<Resolved> {
        self.advance(now_us, Some(mid))
    }

    /// Age outstanding observations without using a price while the source is blind.
    pub fn advance(&mut self, now_us: UnixMicros, mid: Option<PriceQuotePerBase>) -> Vec<Resolved> {
        let mut ended = Vec::new();
        self.open.retain_mut(|(source, side, opened_at_us, path)| {
            let outcome = match mid {
                Some(price) => path.observe(now_us, price),
                None => path.blind_at(now_us),
            };
            let Some(outcome) = outcome else {
                return true;
            };
            ended.push(Resolved {
                source: *source,
                side: *side,
                opened_at_us: *opened_at_us,
                resolved_at_us: now_us,
                outcome,
            });
            false
        });
        let oldest_us = now_us.saturating_sub(self.memory_us);
        for kept in &mut self.ended {
            while kept.front().is_some_and(|(at_us, _)| *at_us < oldest_us) {
                kept.pop_front();
            }
        }
        for resolved in &ended {
            let mut probe = FirstPassageSample::new(1);
            probe.record(resolved.outcome);
            let kept = &mut self.ended[slot(resolved.source, resolved.side)];
            if !probe.is_empty() {
                if kept.len() >= self.settings.capacity {
                    kept.pop_front();
                }
                kept.push_back((now_us, resolved.outcome));
            }
        }
        ended
    }

    /// The first-passage estimate of `source` and `side`; `None` below
    /// the minimum sample.
    #[must_use]
    pub fn estimate(&self, source: Source, side: Direction) -> Option<FirstPassageEstimate> {
        let kept = &self.ended[slot(source, side)];
        let mut sample = FirstPassageSample::new(self.settings.capacity);
        for (_, outcome) in kept {
            sample.record(*outcome);
        }
        sample.estimate(self.settings.min_samples)
    }

    /// Resolved outcomes counted for `source` and `side`.
    #[must_use]
    pub fn count(&self, source: Source, side: Direction) -> usize {
        self.ended[slot(source, side)].len()
    }
}
