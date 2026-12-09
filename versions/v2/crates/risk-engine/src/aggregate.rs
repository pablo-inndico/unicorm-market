//! Aggregator: evaluates every rule, never short-circuits.
use crate::{EntryRiskContext, evaluate_rule};
use v2_risk_contracts::{
    EntryAssessment, RULE_COUNT, RuleCategory, RuleId, RuleOutcome, VerdictClass,
};

/// Builds the complete rule table and its class.
///
/// Class: `Vetoed` with at least one veto; otherwise `Unavailable` when a
/// non-diagnostic rule could not be evaluated; otherwise `Approved` with the
/// product of the reducing scales, which can only shrink the size.
pub fn assess_entry(context: &EntryRiskContext<'_>) -> EntryAssessment {
    let mut outcomes = [RuleOutcome::Allow; RULE_COUNT];
    let (mut vetoed, mut unavailable, mut scale) = (false, false, 1.0_f64);
    for rule in RuleId::ALL {
        let outcome = evaluate_rule(rule, context);
        outcomes[rule.index()] = outcome;
        match outcome {
            RuleOutcome::Veto { .. } => vetoed = true,
            RuleOutcome::NotEvaluated { .. } => {
                unavailable |= rule.category() != RuleCategory::Diagnostic;
            }
            RuleOutcome::Reduce { scale: factor } => scale *= factor.clamp(0.0, 1.0),
            RuleOutcome::Allow | RuleOutcome::Informed { .. } => {}
        }
    }
    let class = if vetoed {
        VerdictClass::Vetoed
    } else if unavailable || scale <= 0.0 {
        VerdictClass::Unavailable
    } else {
        VerdictClass::Approved { scale }
    };
    EntryAssessment {
        outcomes,
        class,
        assessed_at_us: context.now_us,
    }
}
