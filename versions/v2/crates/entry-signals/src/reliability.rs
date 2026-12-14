//! Reliability of the conditional first-passage grid.
//!
//! Definition: the multiclass Brier score of the grid and of its driftless
//! prior on the same predictions, each made before its outcome was known.
//! Formula: `B = mean over predictions of sum_k (p_k - o_k)^2` with `o` the
//! one-hot outcome (target, stop, timeout).
//! Source: Brier (1950), "Verification of Forecasts Expressed in Terms of
//! Probability", Monthly Weather Review 78(1).
//! Rationale: the grid may only support a decision while it predicts at
//! least as well as the theory it shrinks to; otherwise the theory alone
//! is the better estimate and the grid is not admitted.
use crate::{Passage, PathOutcome};
use v2_operation_settings::PassageSettings;

/// Brier scores of the grid and of the prior on the same predictions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reliability {
    scored: u64,
    grid_sum: f64,
    prior_sum: f64,
}

impl Reliability {
    /// Scores two predictions made before `outcome` was known.
    pub fn score(&mut self, grid: &Passage, prior: &Passage, outcome: PathOutcome) {
        let truth = match outcome {
            PathOutcome::Target => [1.0, 0.0, 0.0],
            PathOutcome::Stop => [0.0, 1.0, 0.0],
            PathOutcome::Timeout { .. } => [0.0, 0.0, 1.0],
            PathOutcome::Censored => return,
        };
        let brier = |p: &Passage| {
            let predicted = [p.target, p.stop, p.timeout];
            (0..3)
                .map(|k| (predicted[k] - truth[k]).powi(2))
                .sum::<f64>()
        };
        self.scored += 1;
        self.grid_sum += brier(grid);
        self.prior_sum += brier(prior);
    }
    pub fn scored(&self) -> u64 {
        self.scored
    }
    pub fn grid_brier(&self) -> Option<f64> {
        (self.scored > 0).then(|| self.grid_sum / self.scored as f64)
    }
    pub fn prior_brier(&self) -> Option<f64> {
        (self.scored > 0).then(|| self.prior_sum / self.scored as f64)
    }
    /// Admitted on `min_scored` predictions while the grid scores no worse
    /// than the prior plus the tolerance.
    pub fn admitted(&self, settings: &PassageSettings) -> bool {
        match (self.grid_brier(), self.prior_brier()) {
            (Some(grid), Some(prior)) => {
                self.scored >= settings.min_scored as u64
                    && grid <= prior + settings.brier_tolerance
            }
            _ => false,
        }
    }
    /// Restores persisted sums.
    pub fn restore(scored: u64, grid_sum: f64, prior_sum: f64) -> Self {
        Self {
            scored,
            grid_sum,
            prior_sum,
        }
    }
    /// The sums to persist: scored predictions, grid and prior totals.
    pub fn sums(&self) -> (u64, f64, f64) {
        (self.scored, self.grid_sum, self.prior_sum)
    }
}
