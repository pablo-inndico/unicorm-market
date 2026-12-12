//! The outcome of an offer to the execution port.
use v2_risk_contracts::{RuleId, RuleOutcome};

/// What Entry Risk answered to an offer.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Opened,
    /// Vetoed: every blocking rule in table order. Nothing was opened.
    Vetoed(Vec<(RuleId, RuleOutcome)>),
}
