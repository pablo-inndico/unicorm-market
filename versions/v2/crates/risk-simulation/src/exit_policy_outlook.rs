//! Outlook port of the phantom exit policies and the advantage they feed
//! to Position Risk tier 1. The estimator lives in the analysis layer; the
//! simulation only sees this port.
use crate::RouteCosts;
use v2_execution_economics::{RemainingOutlook, RemainingTerms, remaining_utility};
use v2_risk_engine::Advantage;

/// Conditional first-passage view of one state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlookView {
    pub target: f64,
    pub stop: f64,
    pub timeout: f64,
    /// Expected final position on a timeout: 0 at the stop, 1 at the target.
    pub timeout_position: f64,
    /// Observations behind the view.
    pub samples: f64,
    /// Whether the estimator is admitted and supports this state.
    pub admitted: bool,
}

/// Where the conditional probabilities come from.
pub trait OutlookSource {
    /// Driftless theory: position in (0, 1) and remaining variance in
    /// squared barrier widths.
    fn prior(&self, position: f64, variance_ratio: f64) -> OutlookView;
    /// Empirical estimate; `remaining` is the share of the horizon left.
    fn grid(&self, position: f64, remaining: f64, variance_ratio: f64) -> OutlookView;
}

/// Barriers and clock of a followed position, in basis points since entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub stop_level_bps: f64,
    pub target_level_bps: f64,
    pub elapsed_us: u64,
    pub deadline_us: u64,
    pub horizon_us: u64,
    pub sigma_bps: f64,
}

impl Geometry {
    /// Position between the barriers, share of the horizon left and
    /// remaining variance in squared barrier widths; `None` outside them.
    pub fn state(&self, return_bps: f64) -> Option<(f64, f64, f64)> {
        let width = self.target_level_bps - self.stop_level_bps;
        let left_us = self.deadline_us.saturating_sub(self.elapsed_us);
        if width <= 0.0 || left_us == 0 || self.horizon_us == 0 {
            return None;
        }
        let position = (return_bps - self.stop_level_bps) / width;
        let remaining = (left_us as f64 / self.horizon_us as f64).min(1.0);
        let variance_ratio = self.sigma_bps * self.sigma_bps * remaining / (width * width);
        (position > 0.0 && position < 1.0).then_some((position, remaining, variance_ratio))
    }
}

/// Advantage of staying under `geometry` over closing now for
/// `leave_bps` gross at `leave_cost_bps`.
pub(crate) fn advantage(
    view: &OutlookView,
    geometry: &Geometry,
    remaining: f64,
    (leave_bps, leave_cost_bps): (f64, f64),
    costs: &RouteCosts,
    risk_aversion: f64,
) -> Option<Advantage> {
    let width = geometry.target_level_bps - geometry.stop_level_bps;
    let outlook = RemainingOutlook {
        target: view.target,
        stop: view.stop,
        timeout: view.timeout,
        timeout_return_bps: geometry.stop_level_bps + view.timeout_position * width,
        samples: view.samples,
    };
    let terms = RemainingTerms {
        current_return_bps: leave_bps,
        target_return_bps: geometry.target_level_bps,
        stop_return_bps: geometry.stop_level_bps,
        target_cost_bps: costs.target_bps,
        stop_cost_bps: costs.stop_bps,
        timeout_cost_bps: costs.taker_bps,
        exit_now_cost_bps: leave_cost_bps,
        remaining_sigma_bps: geometry.sigma_bps * remaining.sqrt(),
        risk_aversion,
    };
    let utility = remaining_utility(&terms, &outlook).ok()?;
    Some(Advantage {
        advantage_bps: utility.advantage_bps,
        error_bps: utility.error_bps,
    })
}
