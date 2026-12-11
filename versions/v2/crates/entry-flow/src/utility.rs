//! Expected net utility of a candidate from first-passage frequencies,
//! and its advantage over the clock control.
//!
//! Formula: `EU = p_T x net_T + p_S x net_S + p_O x (mean r_O - cost_O)`
//! in basis points of the entry notional, computed by
//! `execution-economics::expected_net_utility_bps`; the uncertainty is
//! the standard error of the mean outcome, `sqrt((E[x^2] - EU^2) / n)`.
//! Advantage: `A = EU_signal - EU_control`, `se_A = sqrt(se_s^2 +
//! se_c^2)`, pass iff `A - k x se_A > 0` and `>= minimum`, with `k` and
//! `minimum` from `ControlSettings`.
//! Sources: White (2000), "A Reality Check for Data Snooping",
//! Econometrica 68(5); Welch (1947), Biometrika 34.
//! Limitation: `n` counts overlapping candidates, so both errors are
//! lower bounds. The gate only ever adds a veto before Risk.
//!
//! Ported from `signal-shadow::{utility, advantage}`, which cannot be
//! depended on (it links the venue adapter and SQLite). No cost math is
//! duplicated: costs come from the plan figures.
use v2_entry_signals::FirstPassageEstimate;
use v2_execution_economics::{FirstPassage, expected_net_utility_bps};
use v2_operation_settings::ControlSettings;
use v2_risk_contracts::{NetUtilityInput, PlanFigures};
use v2_risk_simulation::UtilitySource;
use v2_runtime_core::{BasisPoints, bps_to_fraction, ratio_to_bps};

/// Probabilities and utility of one candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assessment {
    pub probabilities: FirstPassage,
    pub utility: NetUtilityInput,
    pub samples: usize,
}

/// `None` when the probabilities or the result are not valid numbers.
#[must_use]
pub fn assess(figures: &PlanFigures, estimate: &FirstPassageEstimate) -> Option<Assessment> {
    let notional = figures.entry_notional_quote;
    let probabilities = FirstPassage {
        target: estimate.target,
        stop: estimate.stop,
        timeout: estimate.timeout,
    };
    let timeout_gross = bps_to_fraction(estimate.mean_timeout_return_bps).ok()? * notional;
    let expected_bps = expected_net_utility_bps(figures, probabilities, timeout_gross).ok()?;
    let bps = |quote: f64| ratio_to_bps(quote / notional).ok();
    let (target, stop) = (bps(figures.target.net_quote)?, bps(figures.stop.net_quote)?);
    let timeout = bps(timeout_gross - figures.timeout.cost_at_reference_quote)?;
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

/// Utility source of one candidate: the estimate of its source and side,
/// or none while the sample is too small.
pub struct EmpiricalUtility(pub Option<FirstPassageEstimate>);

impl UtilitySource for EmpiricalUtility {
    fn net_utility(&self, figures: &PlanFigures) -> Option<NetUtilityInput> {
        assess(figures, self.0.as_ref()?).map(|assessment| assessment.utility)
    }
}

/// The comparison of one candidate with its control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advantage {
    pub control_expected_bps: BasisPoints,
    pub advantage_bps: BasisPoints,
    /// Standard error of the advantage.
    pub uncertainty_bps: BasisPoints,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ControlVerdict {
    /// The rule is switched off in the operation settings.
    NotRequired,
    Passed(Advantage),
    /// The control has no estimate yet: nothing to compare with.
    NoControlSample,
    Insufficient(Advantage),
}

impl ControlVerdict {
    #[must_use]
    pub const fn advantage(&self) -> Option<Advantage> {
        match self {
            Self::Passed(advantage) | Self::Insufficient(advantage) => Some(*advantage),
            Self::NotRequired | Self::NoControlSample => None,
        }
    }
    /// Whether this verdict keeps the candidate from Risk.
    #[must_use]
    pub const fn vetoes(&self) -> bool {
        matches!(self, Self::NoControlSample | Self::Insufficient(_))
    }
}

/// Compares a candidate's utility with the control's.
#[must_use]
pub fn control_advantage(
    settings: &ControlSettings,
    candidate: &Assessment,
    control: Option<&Assessment>,
) -> ControlVerdict {
    let compared = control.map(|control| {
        let (own, other) = (candidate.utility, control.utility);
        Advantage {
            control_expected_bps: other.expected_bps,
            advantage_bps: own.expected_bps - other.expected_bps,
            uncertainty_bps: own.uncertainty_bps.hypot(other.uncertainty_bps),
        }
    });
    match compared {
        _ if !settings.required => ControlVerdict::NotRequired,
        None => ControlVerdict::NoControlSample,
        Some(advantage) => {
            let certain =
                advantage.advantage_bps - settings.uncertainty_multiple * advantage.uncertainty_bps;
            // Strictly better than the control; a non-finite comparison
            // is never an advantage.
            let enough = certain > 0.0 && certain >= settings.min_advantage_bps;
            if certain.is_finite() && enough {
                ControlVerdict::Passed(advantage)
            } else {
                ControlVerdict::Insufficient(advantage)
            }
        }
    }
}
