//! Value of holding an open position against leaving it now (doc 04, E2).
//! Economics computes; Position Risk tier 1 decides.
//!
//! Definition: the expected net result of staying under the position's
//! current target, stop and deadline, minus the net result of closing now,
//! in basis points of the entry notional.
//! Formula: `C = p_T (g_T - c_T) + p_S (g_S - c_S) + p_O (E[r_O] - c_O) -
//! lambda x sigma_rest`, `X = x - c_now`, `advantage = C - X`. The entry
//! fee is paid in both branches and appears in neither. The error is the
//! standard error of the mean outcome, `sqrt((sum_k p_k y_k^2 - (sum_k p_k
//! y_k)^2) / n)` with `y_k` the net outcome of each route and `n` the
//! observations behind the probabilities.
//! Sources: optimal stopping as the comparison of continuation and
//! stopping values, Peskir and Shiryaev (2006), "Optimal Stopping and
//! Free-Boundary Problems", ch. 1; mean-variance penalty of the remaining
//! exposure, Almgren and Chriss (2001), "Optimal Execution of Portfolio
//! Transactions", Journal of Risk 3.
//! Rationale for the cost term: an exit cost is paid whether the position
//! closes now or later, so only the difference between the two can argue
//! for or against waiting. Charging the whole exit cost to staying would
//! close every position whose forecast is neutral.
//! Validation: unit tests; the rule built on it is judged in shadow against
//! the static policy on the same trades.
use crate::UtilityError;
use v2_runtime_core::{BasisPoints, Ratio};

/// Conditional first-passage outlook of the open position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemainingOutlook {
    pub target: Ratio,
    pub stop: Ratio,
    pub timeout: Ratio,
    /// Expected signed gross return since entry if the deadline closes it.
    pub timeout_return_bps: BasisPoints,
    /// Observations behind the probabilities; zero when only theory spoke.
    pub samples: f64,
}

/// The position's barriers, route costs and risk price, in basis points
/// of the entry notional. Returns are signed and gross, since entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemainingTerms {
    pub current_return_bps: BasisPoints,
    pub target_return_bps: BasisPoints,
    /// Negative while the stop sits below the entry; positive once it
    /// locks a profit.
    pub stop_return_bps: BasisPoints,
    pub target_cost_bps: BasisPoints,
    pub stop_cost_bps: BasisPoints,
    pub timeout_cost_bps: BasisPoints,
    pub exit_now_cost_bps: BasisPoints,
    /// Standard deviation of the return over the time left.
    pub remaining_sigma_bps: BasisPoints,
    /// Price of one basis point of remaining standard deviation.
    pub risk_aversion: f64,
}

/// Both branches of the decision and their difference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemainingUtility {
    pub continue_bps: BasisPoints,
    pub exit_now_bps: BasisPoints,
    /// `continue_bps - exit_now_bps`: positive favours staying.
    pub advantage_bps: BasisPoints,
    /// Standard error of the advantage; infinite without observations.
    pub error_bps: BasisPoints,
}

/// Compares staying with leaving now. Pure and allocation-free.
pub fn remaining_utility(
    terms: &RemainingTerms,
    outlook: &RemainingOutlook,
) -> Result<RemainingUtility, UtilityError> {
    let p = [outlook.target, outlook.stop, outlook.timeout];
    let each_valid = p.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v));
    if !each_valid || (p[0] + p[1] + p[2] - 1.0).abs() > 1e-9 {
        return Err(UtilityError::InvalidProbabilities);
    }
    let outcomes = [
        terms.target_return_bps - terms.target_cost_bps,
        terms.stop_return_bps - terms.stop_cost_bps,
        outlook.timeout_return_bps - terms.timeout_cost_bps,
    ];
    let mean: f64 = (0..3).map(|k| p[k] * outcomes[k]).sum();
    let second: f64 = (0..3).map(|k| p[k] * outcomes[k] * outcomes[k]).sum();
    let continue_bps = mean - terms.risk_aversion * terms.remaining_sigma_bps;
    let exit_now_bps = terms.current_return_bps - terms.exit_now_cost_bps;
    let advantage_bps = continue_bps - exit_now_bps;
    if !advantage_bps.is_finite() || !continue_bps.is_finite() {
        return Err(UtilityError::NonFinite);
    }
    let error_bps = if outlook.samples > 0.0 {
        ((second - mean * mean).max(0.0) / outlook.samples).sqrt()
    } else {
        f64::INFINITY
    };
    Ok(RemainingUtility {
        continue_bps,
        exit_now_bps,
        advantage_bps,
        error_bps,
    })
}
