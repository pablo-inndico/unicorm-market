//! Rolling root-mean-square scale of a sampled quantity.
//!
//! Definition: the typical magnitude of a signal over a recent window.
//! Formula: `rms = sqrt(sum x_i^2 / n)` over the last `capacity` samples,
//! at most one sample per `sample_us`.
//! Rationale: a fixed threshold on order flow is wrong in every regime but
//! one; dividing by the recent scale makes the threshold a multiple of the
//! usual flow. Validation: unit tests; the trigger rate is reported per run.
use std::collections::VecDeque;

/// Bounded window of spaced samples.
#[derive(Clone, Debug)]
pub struct RollingScale {
    sample_us: u64,
    capacity: usize,
    minimum: usize,
    samples: VecDeque<f64>,
    last_at_us: Option<u64>,
}

impl RollingScale {
    pub fn new(sample_us: u64, capacity: usize, minimum: usize) -> Self {
        Self {
            sample_us,
            capacity,
            minimum,
            samples: VecDeque::with_capacity(capacity),
            last_at_us: None,
        }
    }
    /// Offers a value; it is kept only if one sample period has elapsed.
    pub fn offer(&mut self, now_us: u64, value: f64) {
        let due = self
            .last_at_us
            .is_none_or(|last| now_us >= last.saturating_add(self.sample_us));
        if !due || !value.is_finite() {
            return;
        }
        self.last_at_us = Some(now_us);
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }
    /// `None` below the minimum sample or when the window is flat: a scale
    /// of zero would turn any flow into an infinite score.
    pub fn rms(&self) -> Option<f64> {
        if self.samples.len() < self.minimum {
            return None;
        }
        let sum: f64 = self.samples.iter().map(|value| value * value).sum();
        let rms = (sum / self.samples.len() as f64).sqrt();
        (rms.is_finite() && rms > 0.0).then_some(rms)
    }
    pub fn clear(&mut self) {
        self.samples.clear();
        self.last_at_us = None;
    }
}
