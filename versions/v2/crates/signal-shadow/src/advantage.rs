//! Advantage over the control group: a signal must do better than entering
//! on a clock with the same side, barriers and costs.
//!
//! Definition: expected net utility of the candidate minus the expected net
//! utility of the control (`Algorithm::Baseline`) for the same side and
//! context, both computed from first-passage frequencies on the same cost
//! plan.
//! Formula: `A = EU_signal - EU_control`,
//! `se_A = sqrt(se_signal^2 + se_control^2)` (independent samples),
//! pass iff `A - k x se_A > 0` and `>= minimum`, with `k` and `minimum` from
//! `ControlSettings`.
//! Sources: benchmark-relative evaluation of trading rules, White (2000),
//! "A Reality Check for Data Snooping", Econometrica 68(5); standard error
//! of a difference of means, Welch (1947), Biometrika 34.
//! Hypothesis: a positive utility that the control also shows is paid by
//! the market's drift, not by the signal, and does not persist.
//! Validation: net result of passing candidates against vetoed ones and
//! against the control, per side and context, in shadow.
//! Limitation: both samples overlap in time, so the errors are lower
//! bounds. The rule only ever adds a veto before Risk: it cannot admit a
//! candidate Risk would refuse.
use crate::Assessment;
use v2_operation_settings::ControlSettings;

/// The comparison of one candidate with its control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advantage {
    pub control_expected_bps: f64,
    pub advantage_bps: f64,
    /// Standard error of the advantage.
    pub uncertainty_bps: f64,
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
    pub fn advantage(&self) -> Option<Advantage> {
        match self {
            Self::Passed(advantage) | Self::Insufficient(advantage) => Some(*advantage),
            Self::NotRequired | Self::NoControlSample => None,
        }
    }
    /// The veto text, if this verdict blocks the candidate.
    pub fn veto(&self) -> Option<String> {
        match self {
            Self::NotRequired | Self::Passed(_) => None,
            Self::NoControlSample => Some("ControlAdvantage NoControlSample".to_owned()),
            Self::Insufficient(advantage) => Some(format!(
                "ControlAdvantage Insufficient {:+.2} +/- {:.2} bps",
                advantage.advantage_bps, advantage.uncertainty_bps
            )),
        }
    }
}

/// Compares a candidate's utility with the control's.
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
