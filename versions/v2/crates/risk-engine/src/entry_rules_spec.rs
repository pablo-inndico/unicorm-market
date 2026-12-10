#![cfg(test)]
use crate::entry_support::{golden_figures, healthy};
use crate::{EntryRiskContext, assess_entry, evaluate_rule};
use v2_risk_contracts::{
    MissingReason as M, NetUtilityInput, PlanValidationError, RuleCategory, RuleId as R,
    RuleOutcome as O, VerdictClass, VetoReason as V,
};
use v2_runtime_core::KillSwitch;

const ALLOW: O = O::Allow;
fn veto(reason: V) -> O {
    O::Veto { reason }
}
fn missing(reason: M) -> O {
    O::NotEvaluated { reason }
}
/// Evaluates one rule on the healthy candidate after one edit.
fn with(rule: R, edit: impl FnOnce(&mut EntryRiskContext<'_>)) -> O {
    let figures = golden_figures();
    let mut context = healthy(&figures);
    edit(&mut context);
    evaluate_rule(rule, &context)
}
/// Same, editing the plan figures.
fn with_plan(rule: R, edit: impl FnOnce(&mut v2_risk_contracts::PlanFigures)) -> O {
    let mut figures = golden_figures();
    edit(&mut figures);
    evaluate_rule(rule, &healthy(&figures))
}

#[test]
fn kill_switch_allows_only_when_armed() {
    assert_eq!(with(R::KillSwitch, |_| {}), ALLOW);
    for state in [
        KillSwitch::BlockEntries,
        KillSwitch::ExitOnly,
        KillSwitch::HaltAll,
    ] {
        assert_eq!(
            with(R::KillSwitch, |c| c.kill_switch = state),
            veto(V::KillSwitchNotArmed)
        );
    }
}

#[test]
fn session_vetoes_when_closed() {
    assert_eq!(with(R::Session, |_| {}), ALLOW);
    assert_eq!(
        with(R::Session, |c| c.session_open = false),
        veto(V::SessionClosed)
    );
}

#[test]
fn stale_data_allows_vetoes_and_is_not_evaluated_when_age_is_unknown() {
    assert_eq!(
        with(R::StaleData, |c| c.book_age_us = Some(3_000_000)),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with(R::StaleData, |c| c.book_age_us = Some(3_000_001)),
        veto(V::DataStale)
    );
    assert_eq!(
        with(R::StaleData, |c| c.book_age_us = None),
        missing(M::BookAgeUnknown)
    );
}

#[test]
fn book_validity_vetoes_an_invalid_book() {
    assert_eq!(with(R::BookValidity, |_| {}), ALLOW);
    assert_eq!(
        with(R::BookValidity, |c| c.book_valid = false),
        veto(V::BookInvalid)
    );
}

#[test]
fn spread_allows_vetoes_and_is_not_evaluated_when_unknown() {
    assert_eq!(
        with(R::Spread, |c| c.spread_bps = Some(10.0)),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with(R::Spread, |c| c.spread_bps = Some(10.01)),
        veto(V::SpreadAboveLimit)
    );
    assert_eq!(
        with(R::Spread, |c| c.spread_bps = None),
        missing(M::SpreadUnknown)
    );
    assert_eq!(
        with(R::Spread, |c| c.spread_bps = Some(f64::NAN)),
        missing(M::SpreadUnknown)
    );
}

#[test]
fn cost_plan_validity_requires_a_plan_that_still_validates() {
    assert_eq!(with(R::CostPlanValidity, |_| {}), ALLOW);
    assert_eq!(
        with(R::CostPlanValidity, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
    for error in [
        PlanValidationError::Expired,
        PlanValidationError::ForeignSettings,
        PlanValidationError::OriginChanged,
    ] {
        let figures = golden_figures();
        let mut context = healthy(&figures);
        context.cost_plan = Some((&figures, Err(error)));
        assert_eq!(
            evaluate_rule(R::CostPlanValidity, &context),
            veto(V::CostPlanInvalid(error))
        );
    }
}

#[test]
fn loss_budget_compares_plan_numbers_without_recomputing() {
    assert_eq!(with_plan(R::LossBudget, |_| {}), ALLOW);
    assert_eq!(
        with_plan(R::LossBudget, |f| f.worst_case_loss_quote = 7.5),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with_plan(R::LossBudget, |f| f.worst_case_loss_quote = 7.500_001),
        veto(V::LossAboveBudget)
    );
    assert_eq!(
        with_plan(R::LossBudget, |f| f.worst_case_loss_quote = f64::NAN),
        veto(V::LossAboveBudget)
    );
    assert_eq!(
        with(R::LossBudget, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
}

#[test]
fn leverage_cap_vetoes_above_the_operator_cap() {
    assert_eq!(
        with_plan(R::LeverageCap, |f| f.effective_leverage = 10.0),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with_plan(R::LeverageCap, |f| f.effective_leverage = 10.01),
        veto(V::LeverageAboveCap)
    );
    assert_eq!(
        with_plan(R::LeverageCap, |f| f.effective_leverage = 50.0),
        veto(V::LeverageAboveCap)
    );
    assert_eq!(
        with(R::LeverageCap, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
}

#[test]
fn margin_range_vetoes_outside_the_operator_range() {
    for (margin, expected) in [
        (100.0, ALLOW),
        (500.0, ALLOW),
        (99.99, veto(V::MarginOutOfRange)),
        (500.01, veto(V::MarginOutOfRange)),
    ] {
        assert_eq!(
            with_plan(R::MarginRange, |f| f.margin_used_quote = margin),
            expected,
            "{margin}"
        );
    }
    assert_eq!(
        with(R::MarginRange, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
}

#[test]
fn notional_cap_vetoes_above_max_notional() {
    assert_eq!(
        with_plan(R::NotionalCap, |f| f.entry_notional_quote = 5_000.0),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with_plan(R::NotionalCap, |f| f.entry_notional_quote = 5_000.01),
        veto(V::NotionalAboveCap)
    );
    assert_eq!(
        with(R::NotionalCap, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
}

#[test]
fn liquidation_distance_requires_five_stop_distances() {
    assert_eq!(
        with(R::LiquidationDistance, |c| c.liquidation_distance_bps =
            Some(80.0)),
        ALLOW,
        "exact edge"
    );
    assert_eq!(
        with(R::LiquidationDistance, |c| c.liquidation_distance_bps =
            Some(79.99)),
        veto(V::LiquidationTooClose)
    );
    // On entry, unlike tier 0, an unknown distance blocks: nothing is at stake yet.
    assert_eq!(
        with(R::LiquidationDistance, |c| c.liquidation_distance_bps =
            None),
        missing(M::LiquidationDistanceUnknown)
    );
}

#[test]
fn concentration_vetoes_at_the_position_limit() {
    assert_eq!(with(R::Concentration, |_| {}), ALLOW);
    assert_eq!(
        with(R::Concentration, |c| c.open_positions = 1),
        veto(V::PositionLimitReached)
    );
}

#[test]
fn daily_breaker_opens_on_third_stop_and_at_minus_seven_percent_not_before() {
    assert_eq!(with(R::DailyBreaker, |c| c.ledger.day_stops = 2), ALLOW);
    assert_eq!(
        with(R::DailyBreaker, |c| c.ledger.day_stops = 3),
        veto(V::DailyStopCount)
    );
    // Reference margin 300: -7 % is -21.00.
    assert_eq!(
        with(R::DailyBreaker, |c| c.ledger.day_realized_quote = -20.99),
        ALLOW
    );
    assert_eq!(
        with(R::DailyBreaker, |c| c.ledger.day_realized_quote = -21.0),
        veto(V::DailyLossLimit)
    );
    assert_eq!(
        with(R::DailyBreaker, |c| c.ledger.day_realized_quote = 500.0),
        ALLOW
    );
}

#[test]
fn weekly_breaker_vetoes_while_latched() {
    assert_eq!(
        with(R::WeeklyBreaker, |c| c.ledger.week_realized_quote = -44.99),
        ALLOW
    );
    assert_eq!(
        with(R::WeeklyBreaker, |c| c.ledger.week_realized_quote = -45.0),
        veto(V::WeeklyLossLimit)
    );
    // The latch outlives the week's numbers until the operator resets it.
    assert_eq!(
        with(R::WeeklyBreaker, |c| c.ledger.weekly_latched = true),
        veto(V::WeeklyLossLimit)
    );
}

#[test]
fn breakers_start_open_when_ledger_cannot_be_restored() {
    for rule in [R::DailyBreaker, R::WeeklyBreaker] {
        assert_eq!(
            with(rule, |c| c.ledger.restored = false),
            veto(V::LedgerNotRestored)
        );
    }
}

#[test]
fn reconciliation_divergence_opens_breaker() {
    assert_eq!(with(R::ReconciliationBreaker, |_| {}), ALLOW);
    assert_eq!(
        with(R::ReconciliationBreaker, |c| c.ledger.reconciliation_open =
            true),
        veto(V::ReconciliationDiverged)
    );
}

fn utility(expected_bps: f64, uncertainty_bps: f64) -> Option<NetUtilityInput> {
    Some(NetUtilityInput {
        expected_bps,
        uncertainty_bps,
    })
}

#[test]
fn net_utility_not_evaluated_without_path_authority() {
    assert_eq!(
        with(R::NetUtility, |_| {}),
        missing(M::MissingPathAuthority)
    );
    // A utility number without calibrated path authority is not trusted:
    // terminal quantiles do not imply first-passage probabilities.
    assert_eq!(
        with(R::NetUtility, |c| c.net_utility = utility(50.0, 0.0)),
        missing(M::MissingPathAuthority)
    );
    assert_eq!(
        with(R::NetUtility, |c| c.path_authority = true),
        missing(M::UtilityUnknown)
    );
    assert_eq!(
        with(R::NetUtility, |c| {
            c.path_authority = true;
            c.net_utility = utility(f64::NAN, 1.0);
        }),
        missing(M::UtilityUnknown)
    );
}

#[test]
fn entry_requires_utility_above_materiality_plus_uncertainty() {
    // Materiality 0.5 bps, lambda 1.0, uncertainty 1.2 bps: threshold 1.7 bps.
    let at = |expected_bps: f64| {
        with(R::NetUtility, |c| {
            c.path_authority = true;
            c.net_utility = utility(expected_bps, 1.2);
        })
    };
    assert_eq!(at(4.2), ALLOW);
    assert_eq!(at(1.7), ALLOW, "exact edge");
    assert_eq!(at(1.69), veto(V::UtilityBelowThreshold));
    assert_eq!(at(-3.0), veto(V::UtilityBelowThreshold));
}

#[test]
fn uncertainty_is_discounted_exactly_once() {
    let outcome = |lambda: f64, uncertainty: f64| {
        with(R::NetUtility, |c| {
            c.path_authority = true;
            c.uncertainty_lambda = lambda;
            c.net_utility = utility(2.0, uncertainty);
        })
    };
    assert_eq!(outcome(1.0, 1.5), ALLOW, "2.0 >= 0.5 + 1.5");
    assert_eq!(outcome(1.0, 1.51), veto(V::UtilityBelowThreshold));
    assert_eq!(
        outcome(2.0, 0.75),
        ALLOW,
        "lambda scales the single penalty"
    );
    assert_eq!(outcome(0.0, 99.0), ALLOW, "no hidden second penalty");
}

#[test]
fn candidate_with_authority_and_sufficient_utility_is_approved_at_full_scale() {
    let figures = golden_figures();
    let mut context = healthy(&figures);
    context.path_authority = true;
    context.net_utility = utility(4.2, 1.0);
    assert_eq!(
        assess_entry(&context).class,
        VerdictClass::Approved { scale: 1.0 }
    );
    context.net_utility = utility(1.0, 1.0);
    assert_eq!(assess_entry(&context).class, VerdictClass::Vetoed);
}

#[test]
fn reward_risk_never_vetoes() {
    // Net target 7.7982 over net stop 6.8991: 1.13, reported only.
    match with(R::RewardRisk, |_| {}) {
        O::Informed { value } => assert!((value - 1.1303).abs() < 1e-3, "{value}"),
        other => panic!("{other:?}"),
    }
    for target_net in [-5.0, 0.0, 0.01] {
        let outcome = with_plan(R::RewardRisk, |f| f.target.net_quote = target_net);
        assert!(
            matches!(outcome, O::Informed { .. }),
            "V1 vetoed here: {outcome:?}"
        );
    }
    assert_eq!(
        with(R::RewardRisk, |c| c.cost_plan = None),
        missing(M::CostPlanMissing)
    );
    assert_eq!(R::RewardRisk.category(), RuleCategory::Diagnostic);
}

#[test]
fn aggregator_evaluates_every_rule_without_short_circuit() {
    let figures = golden_figures();
    let mut context = healthy(&figures);
    context.kill_switch = KillSwitch::HaltAll;
    context.book_valid = false;
    context.spread_bps = Some(99.0);
    context.open_positions = 1;
    context.ledger.day_stops = 3;
    let assessment = assess_entry(&context);
    assert_eq!(assessment.class, VerdictClass::Vetoed);
    assert_eq!(assessment.assessed_at_us, context.now_us);
    for rule in R::ALL {
        assert_eq!(
            assessment.outcome(rule),
            evaluate_rule(rule, &context),
            "{rule:?}"
        );
    }
    let vetoes = assessment
        .outcomes
        .iter()
        .filter(|o| matches!(o, O::Veto { .. }))
        .count();
    assert_eq!(vetoes, 5, "every veto is recorded, not only the first");
}

#[test]
fn healthy_candidate_without_path_authority_is_unavailable_not_approved() {
    let figures = golden_figures();
    let assessment = assess_entry(&healthy(&figures));
    assert_eq!(assessment.class, VerdictClass::Unavailable);
    assert_eq!(
        assessment.outcome(R::NetUtility),
        missing(M::MissingPathAuthority)
    );
    let allowed = assessment.outcomes.iter().filter(|o| **o == ALLOW).count();
    assert_eq!(allowed, 15, "all safety and budget rules allow");
}

#[test]
fn missing_plan_makes_the_verdict_unavailable_and_keeps_safety_diagnostics() {
    let figures = golden_figures();
    let mut context = healthy(&figures);
    context.cost_plan = None;
    let assessment = assess_entry(&context);
    assert_eq!(assessment.class, VerdictClass::Unavailable);
    assert_eq!(assessment.outcome(R::KillSwitch), ALLOW);
    assert_eq!(
        assessment.outcome(R::LossBudget),
        missing(M::CostPlanMissing)
    );
}

#[test]
fn model_output_cannot_raise_any_hard_limit() {
    // Whatever the plan figures claim, the operator limits decide.
    let mut seed = 11u64;
    let mut unit = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for _ in 0..2_000 {
        let mut figures = golden_figures();
        figures.effective_leverage = 1.0 + 60.0 * unit();
        figures.margin_used_quote = 2_000.0 * unit();
        figures.entry_notional_quote = 20_000.0 * unit();
        figures.worst_case_loss_quote = 30.0 * unit();
        let context = healthy(&figures);
        let assessment = assess_entry(&context);
        let breaks = figures.effective_leverage > 10.0
            || !(100.0..=500.0).contains(&figures.margin_used_quote)
            || figures.entry_notional_quote > 5_000.0
            || figures.worst_case_loss_quote > figures.loss_budget_quote;
        assert_eq!(
            assessment.class == VerdictClass::Vetoed,
            breaks,
            "{figures:?}"
        );
        assert!(!matches!(assessment.class, VerdictClass::Approved { .. }));
    }
}
