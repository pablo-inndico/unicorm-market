//! Expected net utility of a candidate from empirical first-passage
//! frequencies (Economics' side of the net-utility rule).
//!
//! Formula: `EU = p_T x net_T + p_S x net_S + p_O x (mean r_O - cost_O)`,
//! in basis points of the entry notional (computed by
//! `expected_net_utility_bps`). Uncertainty is the standard error of the
//! mean outcome: `sqrt((E[x^2] - EU^2) / n)` with
//! `E[x^2] = p_T x_T^2 + p_S x_S^2 + p_O (x_O^2 + var r_O)`.
//! Limitation: `n` counts overlapping candidates, so the error is a lower
//! bound of the true uncertainty.
use v2_entry_signals::FirstPassageEstimate;
use v2_execution_economics::{FirstPassage, expected_net_utility_bps};
use v2_risk_contracts::{NetUtilityInput, PlanFigures};
use v2_risk_simulation::UtilitySource;

/// Probabilities and utility of one candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assessment {
    pub probabilities: FirstPassage,
    pub utility: NetUtilityInput,
    pub samples: usize,
}

/// `None` when the probabilities or the result are not valid numbers.
pub fn assess(figures: &PlanFigures, estimate: &FirstPassageEstimate) -> Option<Assessment> {
    let notional = figures.entry_notional_quote;
    let probabilities = FirstPassage {
        target: estimate.target,
        stop: estimate.stop,
        timeout: estimate.timeout,
    };
    let timeout_gross = estimate.mean_timeout_return_bps / 10_000.0 * notional;
    let expected_bps = expected_net_utility_bps(figures, probabilities, timeout_gross).ok()?;
    let bps = |quote: f64| quote / notional * 10_000.0;
    let (target, stop) = (bps(figures.target.net_quote), bps(figures.stop.net_quote));
    let timeout = bps(timeout_gross - figures.timeout.cost_at_reference_quote);
    let second_moment = estimate.target * target * target
        + estimate.stop * stop * stop
        + estimate.timeout * (timeout * timeout + estimate.timeout_return_variance);
    let variance = (second_moment - expected_bps * expected_bps).max(0.0);
    let uncertainty_bps = (variance / estimate.samples.max(1) as f64).sqrt();
    uncertainty_bps.is_finite().then_some(Assessment {
        probabilities,
        utility: NetUtilityInput {
            expected_bps,
            uncertainty_bps,
        },
        samples: estimate.samples,
    })
}

/// Utility source of one candidate: the estimate of its algorithm and side,
/// or none while the sample is too small.
pub struct EmpiricalUtility(pub Option<FirstPassageEstimate>);

impl UtilitySource for EmpiricalUtility {
    fn net_utility(&self, figures: &PlanFigures) -> Option<NetUtilityInput> {
        assess(figures, self.0.as_ref()?).map(|assessment| assessment.utility)
    }
}
