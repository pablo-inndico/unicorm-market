//! Response curve of a signal: what the midpoint does after a candidate.
//!
//! Definition: the mean signed midpoint return of the candidates of one
//! signal and side at fixed horizons after the candidate, next to the same
//! curve of the clock control group.
//! Formula: `r_h = sign x (mid(t0 + h) / mid(t0) - 1) x 10^4`, read on the
//! first observation at or after `t0 + h`; per horizon the mean, the sample
//! variance and the standard error `sqrt(s^2 / n)`. Advantage over the
//! control: `mean_signal - mean_control` with error
//! `sqrt(se_signal^2 + se_control^2)`. The information horizon is the last
//! horizon whose advantage exceeds `k` errors.
//! Sources: event-time impulse response of prices to trades, Hasbrouck
//! (1991), "Measuring the Information Content of Stock Trades", Journal of
//! Finance 46(1); horizon dependence of order-flow impact, Cont, Kukanov
//! and Stoikov (2014).
//! Hypothesis: a book signal informs for seconds; beyond its information
//! horizon a position carries variance and no expected drift. Validation:
//! the curve is measured against the control on the same horizons, and the
//! information horizon is only stated on `min_candidates` per horizon.
//! Limitation: overlapping candidates are not independent, so the errors
//! are lower bounds.
use crate::Direction;
use v2_operation_settings::{Horizons, ResponseSettings};

/// Follows one candidate through the horizons of the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResponseProbe {
    sign: f64,
    origin_mid: f64,
    opened_at_us: u64,
    next: u8,
}

impl ResponseProbe {
    pub fn open(direction: Direction, origin_mid: f64, opened_at_us: u64) -> Self {
        Self {
            sign: direction.sign(),
            origin_mid,
            opened_at_us,
            next: 0,
        }
    }
    /// Offers a midpoint. Returns the index of the next horizon reached and
    /// its signed return in basis points; call again until `None`, since
    /// one late observation can serve several horizons.
    pub fn observe(&mut self, now_us: u64, mid: f64, horizons: &Horizons) -> Option<(usize, f64)> {
        let index = usize::from(self.next);
        let horizon_us = horizons.0.get(index)?.saturating_mul(1_000_000);
        if now_us < self.opened_at_us.saturating_add(horizon_us) {
            return None;
        }
        self.next += 1;
        let return_bps = self.sign * (mid / self.origin_mid - 1.0) * 10_000.0;
        Some((index, return_bps))
    }
    /// Whether every horizon was reported.
    pub fn finished(&self) -> bool {
        usize::from(self.next) >= 8
    }
}

/// Running moments of the signed return at each horizon.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResponseCurve {
    count: [u64; 8],
    sum: [f64; 8],
    sum_squares: [f64; 8],
}

impl ResponseCurve {
    pub fn record(&mut self, index: usize, return_bps: f64) {
        if index < 8 && return_bps.is_finite() {
            self.count[index] += 1;
            self.sum[index] += return_bps;
            self.sum_squares[index] += return_bps * return_bps;
        }
    }
    pub fn count(&self, index: usize) -> u64 {
        self.count.get(index).copied().unwrap_or(0)
    }
    /// Mean return at a horizon; `None` below `minimum` candidates.
    pub fn mean(&self, index: usize, minimum: usize) -> Option<f64> {
        let count = self.count(index);
        (count > 0 && count >= minimum as u64).then(|| self.sum[index] / count as f64)
    }
    /// Standard error of the mean; needs two candidates.
    pub fn standard_error(&self, index: usize) -> Option<f64> {
        let count = self.count(index);
        if count < 2 {
            return None;
        }
        let n = count as f64;
        let mean = self.sum[index] / n;
        let variance = ((self.sum_squares[index] - n * mean * mean) / (n - 1.0)).max(0.0);
        Some((variance / n).sqrt())
    }
    /// Mean return above the control's at a horizon, and its error.
    pub fn advantage(&self, control: &Self, index: usize, minimum: usize) -> Option<(f64, f64)> {
        let difference = self.mean(index, minimum)? - control.mean(index, minimum)?;
        let (own, other) = (self.standard_error(index)?, control.standard_error(index)?);
        Some((difference, (own * own + other * other).sqrt()))
    }
    /// Index of the last horizon at which the signal still beats the
    /// control by more than `uncertainty_multiple` errors.
    pub fn information_horizon(
        &self,
        control: &Self,
        settings: &ResponseSettings,
    ) -> Option<usize> {
        (0..8).rev().find(|index| {
            self.advantage(control, *index, settings.min_candidates)
                .is_some_and(|(difference, error)| {
                    difference - settings.uncertainty_multiple * error > 0.0
                })
        })
    }
}
