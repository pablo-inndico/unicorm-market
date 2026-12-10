//! First-passage samples per algorithm, side and market context.
use crate::Algorithm;
use std::collections::HashMap;
use v2_entry_signals::{ContextBucket, FirstPassageEstimate, FirstPassageSample, PathOutcome};
use v2_risk_contracts::TradeSide;

/// Resolved candidates required before a probability is stated.
pub const MIN_SAMPLES: usize = 50;
/// Only the most recent outcomes count, so the estimate follows the regime.
const CAPACITY: usize = 400;

type Key = (Algorithm, bool, Option<ContextBucket>);

/// Walk-forward first-passage frequencies: only resolved outcomes of
/// earlier candidates are ever counted. Each outcome feeds the pooled
/// sample of its algorithm and side and the sample of its context bucket.
#[derive(Clone, Debug, Default)]
pub struct Calibration {
    samples: HashMap<Key, FirstPassageSample>,
}

impl Calibration {
    pub fn record(
        &mut self,
        algorithm: Algorithm,
        side: TradeSide,
        bucket: ContextBucket,
        outcome: PathOutcome,
    ) {
        let long = side == TradeSide::Long;
        for key in [(algorithm, long, None), (algorithm, long, Some(bucket))] {
            let sample = self.samples.entry(key);
            sample
                .or_insert_with(|| FirstPassageSample::new(CAPACITY))
                .record(outcome);
        }
    }
    /// The estimate of the candidate's own context bucket when that bucket
    /// has `MIN_SAMPLES` resolved candidates (`"bucket"`), else the pooled
    /// estimate of the algorithm and side (`"pooled"`), else `None`. An
    /// unknown context never has its own estimate.
    pub fn estimate(
        &self,
        algorithm: Algorithm,
        side: TradeSide,
        bucket: ContextBucket,
    ) -> Option<(FirstPassageEstimate, &'static str)> {
        let long = side == TradeSide::Long;
        let of = |key: Key| self.samples.get(&key)?.estimate(MIN_SAMPLES);
        let own = Some(bucket).filter(|bucket| *bucket != ContextBucket::Unknown);
        let own = own.and_then(|bucket| of((algorithm, long, Some(bucket))));
        match own {
            Some(estimate) => Some((estimate, "bucket")),
            None => of((algorithm, long, None)).map(|estimate| (estimate, "pooled")),
        }
    }
    /// Resolved outcomes pooled for this algorithm and side.
    pub fn count(&self, algorithm: Algorithm, side: TradeSide) -> usize {
        let key = (algorithm, side == TradeSide::Long, None);
        self.samples.get(&key).map_or(0, FirstPassageSample::len)
    }
}
