//! The resolved history of past candidates, per source and side.
//!
//! Walk-forward first-passage frequencies: every candidate, of the fusion
//! and of the clock control, is followed on the midpoint as a virtual
//! path with its own barriers; only paths that already ended are counted.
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
}

const fn slot(source: Source, side: Direction) -> usize {
    let source = match source {
        Source::Fusion => 0,
        Source::Clock => 2,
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
    pub outcome: PathOutcome,
}

/// Open virtual paths and the outcomes of those that ended.
#[derive(Clone, Debug)]
pub struct History {
    settings: CalibrationSettings,
    samples: [FirstPassageSample; 4],
    open: VecDeque<(Source, Direction, UnixMicros, VirtualPath)>,
}

impl History {
    #[must_use]
    pub fn new(settings: &CalibrationSettings) -> Self {
        let sample = || FirstPassageSample::new(settings.capacity);
        Self {
            settings: *settings,
            samples: [sample(), sample(), sample(), sample()],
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

    /// Offers a midpoint to every open path; those that end on it are
    /// counted and returned, oldest first.
    pub fn observe(&mut self, now_us: UnixMicros, mid: PriceQuotePerBase) -> Vec<Resolved> {
        let mut ended = Vec::new();
        self.open.retain_mut(|(source, side, opened_at_us, path)| {
            let Some(outcome) = path.observe(now_us, mid) else {
                return true;
            };
            ended.push(Resolved {
                source: *source,
                side: *side,
                opened_at_us: *opened_at_us,
                outcome,
            });
            false
        });
        for resolved in &ended {
            self.samples[slot(resolved.source, resolved.side)].record(resolved.outcome);
        }
        ended
    }

    /// The first-passage estimate of `source` and `side`; `None` below
    /// the minimum sample.
    #[must_use]
    pub fn estimate(&self, source: Source, side: Direction) -> Option<FirstPassageEstimate> {
        self.samples[slot(source, side)].estimate(self.settings.min_samples)
    }

    /// Resolved outcomes counted for `source` and `side`.
    #[must_use]
    pub fn count(&self, source: Source, side: Direction) -> usize {
        self.samples[slot(source, side)].len()
    }
}
