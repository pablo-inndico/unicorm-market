//! First-passage samples per algorithm and side.
use crate::Algorithm;
use std::collections::HashMap;
use v2_entry_signals::{FirstPassageEstimate, FirstPassageSample, PathOutcome};
use v2_risk_contracts::TradeSide;

/// Resolved candidates required before a probability is stated.
pub const MIN_SAMPLES: usize = 50;
/// Only the most recent outcomes count, so the estimate follows the regime.
const CAPACITY: usize = 400;

/// Walk-forward first-passage frequencies: only resolved outcomes of
/// earlier candidates are ever counted.
#[derive(Clone, Debug, Default)]
pub struct Calibration {
    samples: HashMap<(Algorithm, bool), FirstPassageSample>,
}

impl Calibration {
    pub fn record(&mut self, algorithm: Algorithm, side: TradeSide, outcome: PathOutcome) {
        let key = (algorithm, side == TradeSide::Long);
        let sample = self.samples.entry(key);
        sample
            .or_insert_with(|| FirstPassageSample::new(CAPACITY))
            .record(outcome);
    }
    /// `None` until `MIN_SAMPLES` candidates of this algorithm and side
    /// have resolved.
    pub fn estimate(&self, algorithm: Algorithm, side: TradeSide) -> Option<FirstPassageEstimate> {
        let key = (algorithm, side == TradeSide::Long);
        self.samples.get(&key)?.estimate(MIN_SAMPLES)
    }
    /// Resolved outcomes held for this algorithm and side.
    pub fn count(&self, algorithm: Algorithm, side: TradeSide) -> usize {
        let key = (algorithm, side == TradeSide::Long);
        self.samples.get(&key).map_or(0, FirstPassageSample::len)
    }
}
