//! Volatility-scaled barriers for the shadow probe.
//!
//! Definition: the target and stop distances are multiples of the realized
//! volatility of the midpoint over one trade horizon.
//! Formula: `sigma_H = sqrt(sum r_i^2) x sqrt(H / span)`, with `r_i` the
//! log return between consecutive one-second samples of the last `H`;
//! `stop = clamp(k_S x sigma_H)`, `target = max(k_T x sigma_H, c x cost)`.
//! Source: realized variance (Andersen and Bollerslev 1998); volatility-
//! scaled triple barriers (Lopez de Prado 2018, ch. 3).
//! Hypothesis: fixed 30/16 bps barriers ignore the regime, so stops fire on
//! noise when the horizon volatility exceeds them. Validation: compare stop,
//! target and timeout shares against the fixed-barrier runs in shadow.
//! The multiples are probe parameters, not a calibrated policy.
use std::collections::VecDeque;
use v2_runtime_core::{BasisPoints, PriceQuotePerBase, UnixMicros};

const SAMPLE_US: u64 = 1_000_000;
const HORIZON_US: u64 = 600_000_000;
const MIN_SPAN_US: u64 = 540_000_000;
const MIN_SAMPLES: usize = 480;
const STOP_MULTIPLE: f64 = 1.0;
const TARGET_MULTIPLE: f64 = 1.5;
const TARGET_COST_MULTIPLE: f64 = 3.0;
const STOP_RANGE_BPS: (f64, f64) = (8.0, 80.0);
const MAX_TARGET_BPS: f64 = 200.0;

/// Barrier distances and the volatility they were derived from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barriers {
    pub target_bps: BasisPoints,
    pub stop_bps: BasisPoints,
    pub sigma_bps: BasisPoints,
}

/// Rolling one-second midpoint samples covering one horizon.
#[derive(Clone, Debug, Default)]
pub struct VolatilityBarriers {
    samples: VecDeque<(UnixMicros, PriceQuotePerBase)>,
}

impl VolatilityBarriers {
    /// Offers a midpoint; at most one sample per second is kept.
    pub fn push(&mut self, now_us: UnixMicros, mid: PriceQuotePerBase) {
        if !(mid.is_finite() && mid > 0.0) {
            return;
        }
        if self
            .samples
            .back()
            .is_some_and(|(at, _)| now_us < at + SAMPLE_US)
        {
            return;
        }
        self.samples.push_back((now_us, mid));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| at + HORIZON_US < now_us)
        {
            self.samples.pop_front();
        }
    }
    /// `None` until the window covers enough of the horizon: barriers are
    /// never derived from a partial or stale volatility estimate.
    pub fn barriers(
        &self,
        now_us: UnixMicros,
        round_trip_cost_bps: BasisPoints,
    ) -> Option<Barriers> {
        let (first, last) = (self.samples.front()?.0, self.samples.back()?.0);
        let span = last.saturating_sub(first);
        let fresh = now_us.saturating_sub(last) <= 5 * SAMPLE_US;
        if !fresh || span < MIN_SPAN_US || self.samples.len() < MIN_SAMPLES {
            return None;
        }
        let mut sum_squares = 0.0;
        let mut previous = self.samples.front()?.1;
        for &(_, mid) in self.samples.iter().skip(1) {
            let log_return = (mid / previous).ln();
            sum_squares += log_return * log_return;
            previous = mid;
        }
        let sigma_bps = (sum_squares * HORIZON_US as f64 / span as f64).sqrt() * 10_000.0;
        if !sigma_bps.is_finite() {
            return None;
        }
        let stop_bps = (STOP_MULTIPLE * sigma_bps).clamp(STOP_RANGE_BPS.0, STOP_RANGE_BPS.1);
        let floor = TARGET_COST_MULTIPLE * round_trip_cost_bps;
        let target_bps = (TARGET_MULTIPLE * sigma_bps).max(floor).min(MAX_TARGET_BPS);
        Some(Barriers {
            target_bps,
            stop_bps,
            sigma_bps,
        })
    }
}
