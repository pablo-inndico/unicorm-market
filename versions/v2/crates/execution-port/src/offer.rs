//! A candidate offered with everything its decision rests on.
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::{RuleId, RuleOutcome};
use v2_risk_simulation::{EntryPolicy, EntryView, UtilitySource};
use v2_runtime_core::UnixMicros;

/// One candidate with the immutable values of its decision: the market
/// view, the utility of its side, the thresholds Entry Risk is asked with
/// and the terms its cost plan is built from. Built once per decision.
pub struct Offer<'a> {
    pub name: &'static str,
    /// Exchange time of the decision.
    pub now_us: UnixMicros,
    pub view: &'a EntryView<'a>,
    pub utility: &'a dyn UtilitySource,
    pub policy: &'a EntryPolicy,
    pub terms: PlanTerms,
}

/// What Entry Risk answered to an offer.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Opened,
    /// Vetoed: every blocking rule in table order. Nothing was opened.
    Vetoed(Vec<(RuleId, RuleOutcome)>),
}
