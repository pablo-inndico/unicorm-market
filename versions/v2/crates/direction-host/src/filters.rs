//! The Kalman trend filters of the host: one at the grid step for the
//! timing piece and one per slow rung.
//!
//! Each filter observes the midpoint of a closed grid sample and the
//! aggressor imbalance since its previous observation. A rung's filter
//! observes every `window / (min_observations x step)` steps, so it has
//! seen exactly its own window when it becomes usable: its warm-up is the
//! rung, and its innovation is a move at that horizon.
use v2_entry_signals::pieces::KalmanTrend;
use v2_operation_settings::{KalmanTrendPieceSettings, OperationSnapshot};

use crate::grid::Sample;
use crate::rungs::rungs;
use crate::windows;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Filter {
    every_steps: u64,
    state: Option<KalmanTrend>,
    previous: Option<Sample>,
}

impl Filter {
    fn observe(&mut self, step: u64, sample: &Sample, keys: &KalmanTrendPieceSettings) {
        let Some(book) = sample.book.filter(|_| step % self.every_steps == 0) else {
            return;
        };
        let pressure = self
            .previous
            .map_or(0.0, |previous| windows::flow_imbalance(&previous, sample));
        let next = match self.state {
            Some(state) => state.observe(book.mid, pressure, keys),
            None => KalmanTrend::start(book.mid, pressure),
        };
        // An observation the filter cannot use leaves it where it was.
        self.state = next.or(self.state);
        self.previous = Some(*sample);
    }
}

/// The timing filter and the four rung filters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Filters {
    keys: KalmanTrendPieceSettings,
    timing: Filter,
    rungs: [Filter; 4],
}

impl Filters {
    pub(crate) fn new(settings: &OperationSnapshot) -> Self {
        let step_us = settings.direction.host.grid_step_us.max(1);
        let needed =
            u64::try_from(settings.pieces.kalman_trend.min_observations).unwrap_or(u64::MAX);
        let filter = |every_steps: u64| Filter {
            every_steps: every_steps.max(1),
            state: None,
            previous: None,
        };
        Self {
            keys: settings.pieces.kalman_trend,
            timing: filter(1),
            rungs: rungs(&settings.direction.ladder)
                .map(|rung| filter(rung.window_us / needed.max(1).saturating_mul(step_us))),
        }
    }

    /// Offers the sample closed at step index `step` to every filter.
    pub(crate) fn observe(&mut self, step: u64, sample: &Sample) {
        let keys = self.keys;
        self.timing.observe(step, sample, &keys);
        for filter in &mut self.rungs {
            filter.observe(step, sample, &keys);
        }
    }

    pub(crate) const fn timing(&self) -> Option<KalmanTrend> {
        self.timing.state
    }

    pub(crate) const fn rung(&self, index: usize) -> Option<KalmanTrend> {
        self.rungs[index].state
    }
}
