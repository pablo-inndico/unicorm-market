//! Target and stop of a candidate, in basis points from the midpoint.
//!
//! Definition: `sigma` is the realized volatility of the midpoint over
//! the trade horizon, from one-second log returns:
//! `sigma = sqrt(sum r_i^2 x horizon / span) x 10^4`.
//! `stop = clamp(stop_multiple x sigma, stop_min, stop_max)`.
//! `floor = target_cost_multiple x round_trip_cost`,
//! `target = min(max(target_multiple x sigma, floor), target_max)`, and
//! then never beyond the nearest opposing zone: `target = min(target,
//! zone_ahead)`. When the zone leaves less than `floor`, there is no room
//! to pay the costs before the opposing zone and no barrier is stated.
//!
//! Source: the volatility rule is that of `risk-shadow::barriers`, ported
//! because that crate links the venue adapter and SQLite; realized
//! variance from high-frequency returns, Andersen and Bollerslev (1998),
//! International Economic Review 39(4). The zone cap is a hypothesis of
//! this chain: a target behind a wall of resting or traded liquidity is
//! reached less often than its distance suggests. Validation: targets
//! reached with and without the cap, on the recorded candidates.
use std::collections::VecDeque;

use v2_operation_settings::BarrierSettings;
use v2_runtime_core::{
    BasisPoints, MICROS_PER_SECOND, PriceQuotePerBase, UnixMicros, fraction_to_bps,
};

const SAMPLE_US: u64 = MICROS_PER_SECOND;

/// Barrier distances and the volatility they were placed with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barriers {
    pub target_bps: BasisPoints,
    pub stop_bps: BasisPoints,
    pub sigma_bps: BasisPoints,
}

/// One midpoint per second over one horizon, on the exchange clock.
#[derive(Clone, Debug)]
pub struct MidWindow {
    settings: BarrierSettings,
    samples: VecDeque<(UnixMicros, PriceQuotePerBase)>,
}

impl MidWindow {
    #[must_use]
    pub fn new(settings: &BarrierSettings) -> Self {
        Self {
            settings: *settings,
            samples: VecDeque::new(),
        }
    }

    /// Offers a midpoint; at most one sample per second is kept.
    pub fn push(&mut self, now_us: UnixMicros, mid: PriceQuotePerBase) {
        let early = |(at, _): &(u64, f64)| now_us < at + SAMPLE_US;
        if !(mid.is_finite() && mid > 0.0) || self.samples.back().is_some_and(early) {
            return;
        }
        self.samples.push_back((now_us, mid));
        let horizon_us = self.settings.horizon_secs * SAMPLE_US;
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| at + horizon_us < now_us)
        {
            self.samples.pop_front();
        }
    }

    /// Realized volatility over the horizon; `None` until the window
    /// covers enough of it, or when its newest sample is stale.
    #[must_use]
    pub fn sigma_bps(&self, now_us: UnixMicros) -> Option<BasisPoints> {
        let settings = &self.settings;
        let (first, last) = (self.samples.front()?.0, self.samples.back()?.0);
        let span_us = last.saturating_sub(first);
        let fresh = now_us.saturating_sub(last) <= 5 * SAMPLE_US;
        let covered = span_us >= settings.min_span_secs * SAMPLE_US;
        if !fresh || !covered || self.samples.len() < settings.min_samples {
            return None;
        }
        let mut sum_squares = 0.0;
        let mut previous = self.samples.front()?.1;
        for &(_, mid) in self.samples.iter().skip(1) {
            let log_return = (mid / previous).ln();
            sum_squares += log_return * log_return;
            previous = mid;
        }
        let horizon_us = (settings.horizon_secs * SAMPLE_US) as f64;
        let sigma = (sum_squares * horizon_us / span_us as f64).sqrt();
        fraction_to_bps(sigma)
            .ok()
            .filter(|sigma_bps| sigma_bps.is_finite())
    }
}

/// The barriers of a candidate with `sigma_bps` of volatility whose
/// nearest opposing zone is `zone_ahead_bps` away; `None` when that zone
/// leaves no room to pay `round_trip_cost_bps`.
#[must_use]
pub fn place(
    sigma_bps: BasisPoints,
    zone_ahead_bps: Option<BasisPoints>,
    round_trip_cost_bps: BasisPoints,
    settings: &BarrierSettings,
) -> Option<Barriers> {
    let stop_bps =
        (settings.stop_multiple * sigma_bps).clamp(settings.stop_min_bps, settings.stop_max_bps);
    let floor = settings.target_cost_multiple * round_trip_cost_bps;
    let target_bps = (settings.target_multiple * sigma_bps)
        .max(floor)
        .min(settings.target_max_bps);
    let target_bps = zone_ahead_bps.map_or(target_bps, |zone| target_bps.min(zone));
    let stated = target_bps.is_finite() && stop_bps.is_finite() && target_bps >= floor;
    stated.then_some(Barriers {
        target_bps,
        stop_bps,
        sigma_bps,
    })
}
