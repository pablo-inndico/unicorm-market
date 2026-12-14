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
//! The multiples are probe parameters, not a calibrated policy: defaults of
//! `BarrierSettings`, in force through the operation settings snapshot.
use std::collections::VecDeque;
use v2_operation_settings::BarrierSettings;
use v2_runtime_core::{BasisPoints, PriceQuotePerBase, UnixMicros};

/// Sampling grid of the estimator: one midpoint per second.
const SAMPLE_US: u64 = 1_000_000;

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
    settings: BarrierSettings,
    samples: VecDeque<(UnixMicros, PriceQuotePerBase)>,
}

impl VolatilityBarriers {
    /// `Default` uses the documented defaults; an operating process passes
    /// the section of its operation settings snapshot.
    pub fn new(settings: &BarrierSettings) -> Self {
        Self {
            settings: *settings,
            samples: VecDeque::new(),
        }
    }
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
        let horizon_us = self.settings.horizon_secs * 1_000_000;
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| at + horizon_us < now_us)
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
        let settings = &self.settings;
        let (horizon_us, min_span_us) = (
            settings.horizon_secs * 1_000_000,
            settings.min_span_secs * 1_000_000,
        );
        let (first, last) = (self.samples.front()?.0, self.samples.back()?.0);
        let span = last.saturating_sub(first);
        let fresh = now_us.saturating_sub(last) <= 5 * SAMPLE_US;
        if !fresh || span < min_span_us || self.samples.len() < settings.min_samples {
            return None;
        }
        let mut sum_squares = 0.0;
        let mut previous = self.samples.front()?.1;
        for &(_, mid) in self.samples.iter().skip(1) {
            let log_return = (mid / previous).ln();
            sum_squares += log_return * log_return;
            previous = mid;
        }
        let sigma_bps = (sum_squares * horizon_us as f64 / span as f64).sqrt() * 10_000.0;
        if !sigma_bps.is_finite() {
            return None;
        }
        let stop_bps = (settings.stop_multiple * sigma_bps)
            .clamp(settings.stop_min_bps, settings.stop_max_bps);
        let floor = settings.target_cost_multiple * round_trip_cost_bps;
        let target = (settings.target_multiple * sigma_bps).max(floor);
        let target_bps = target.min(settings.target_max_bps);
        Some(Barriers {
            target_bps,
            stop_bps,
            sigma_bps,
        })
    }
}
