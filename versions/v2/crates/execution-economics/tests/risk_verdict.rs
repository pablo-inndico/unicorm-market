//! Identity and expiry of `RiskVerdict` over a real cost plan.
#[path = "../../../fixtures/baseline-input.rs"]
mod inputs;
#[path = "support/mod.rs"]
mod support;
use std::sync::Arc;
use v2_execution_economics::build_cost_plan;
use v2_risk_contracts::*;

fn table(class: VerdictClass) -> EntryAssessment {
    EntryAssessment {
        outcomes: [RuleOutcome::Allow; RULE_COUNT],
        class,
        assessed_at_us: inputs::NOW + 10,
    }
}

#[test]
fn verdict_retains_the_same_settings_and_plan_and_expires_at_the_earliest_validity() {
    let intent = support::intent();
    let plan = build_cost_plan(&support::request(&intent)).unwrap();
    let approved = table(VerdictClass::Approved { scale: 1.0 });
    let verdict = RiskVerdict::seal(
        intent.settings().clone(),
        Some(plan.clone()),
        approved,
        inputs::NOW + 400,
        37,
    )
    .unwrap();
    assert!(Arc::ptr_eq(verdict.settings(), intent.settings()));
    assert!(Arc::ptr_eq(verdict.cost_plan().unwrap(), &plan));
    assert_eq!(
        verdict.expires_at_us(),
        inputs::NOW + 400,
        "candidate expires before the plan"
    );
    let later = RiskVerdict::seal(
        intent.settings().clone(),
        Some(plan.clone()),
        approved,
        inputs::NOW + 9_000,
        37,
    )
    .unwrap();
    assert_eq!(
        later.expires_at_us(),
        plan.expires_at_us(),
        "the plan expires first"
    );
    assert_eq!(
        (verdict.latency_us(), verdict.assessed_at_us()),
        (37, inputs::NOW + 10)
    );
    assert_eq!(verdict.policy_version(), ENTRY_RISK_POLICY_VERSION);
}

#[test]
fn approved_verdict_is_not_entry_permission() {
    let intent = support::intent();
    let plan = build_cost_plan(&support::request(&intent)).unwrap();
    let verdict = RiskVerdict::seal(
        intent.settings().clone(),
        Some(plan),
        table(VerdictClass::Approved { scale: 1.0 }),
        inputs::NOW + 400,
        1,
    )
    .unwrap();
    assert_eq!(verdict.class(), VerdictClass::Approved { scale: 1.0 });
    assert_eq!(verdict.entry_authority(), EntryAuthority::NotGranted);
}

#[test]
fn verdict_rejects_foreign_settings_foreign_plan_and_reuse_after_expiry() {
    let intent = support::intent();
    let settings = intent.settings();
    let plan = build_cost_plan(&support::request(&intent)).unwrap();
    let verdict = RiskVerdict::seal(
        settings.clone(),
        Some(plan.clone()),
        table(VerdictClass::Vetoed),
        inputs::NOW + 400,
        1,
    )
    .unwrap();
    assert_eq!(
        verdict.validate(settings, Some(&plan), inputs::NOW + 400),
        Ok(())
    );
    assert_eq!(
        verdict.validate(settings, Some(&plan), inputs::NOW + 401),
        Err(VerdictValidationError::Expired)
    );
    assert_eq!(
        verdict.validate(settings, Some(&plan), inputs::NOW + 9),
        Err(VerdictValidationError::TimeBeforeAssessment)
    );
    let copy = Arc::new((**settings).clone());
    assert_eq!(
        verdict.validate(&copy, Some(&plan), inputs::NOW + 20),
        Err(VerdictValidationError::ForeignSettings)
    );
    let twin = build_cost_plan(&support::request(&intent)).unwrap();
    assert_eq!(
        verdict.validate(settings, Some(&twin), inputs::NOW + 20),
        Err(VerdictValidationError::ForeignCostPlan)
    );
    assert_eq!(
        verdict.validate(settings, None, inputs::NOW + 20),
        Err(VerdictValidationError::ForeignCostPlan)
    );
    // Sealing refuses a plan built over other Settings, and an already expired candidate.
    assert_eq!(
        RiskVerdict::seal(
            copy,
            Some(plan.clone()),
            table(VerdictClass::Vetoed),
            inputs::NOW + 400,
            1
        )
        .unwrap_err(),
        VerdictValidationError::ForeignSettings
    );
    assert_eq!(
        RiskVerdict::seal(
            settings.clone(),
            Some(plan),
            table(VerdictClass::Vetoed),
            inputs::NOW + 9,
            1
        )
        .unwrap_err(),
        VerdictValidationError::Expired
    );
}

#[test]
fn unavailable_verdict_has_no_rule_table_and_blocks() {
    let intent = support::intent();
    let verdict = RiskVerdict::unavailable(
        intent.settings().clone(),
        VerdictUnavailable::DeadlineMissed,
        inputs::NOW + 10,
        5_001,
    );
    assert_eq!(verdict.class(), VerdictClass::Unavailable);
    assert_eq!(
        verdict.unavailable_reason(),
        Some(VerdictUnavailable::DeadlineMissed)
    );
    assert!(verdict.outcomes().is_none() && verdict.cost_plan().is_none());
    assert_eq!(
        verdict.expires_at_us(),
        inputs::NOW + 10,
        "nothing to reuse"
    );
    assert_eq!(verdict.entry_authority(), EntryAuthority::NotGranted);
}
