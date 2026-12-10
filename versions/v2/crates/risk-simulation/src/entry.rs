//! Entry Risk assessment of one shadow candidate.
use crate::trade::{LIQUIDATION_DISTANCE_BPS, TIER0};
use crate::{EntryView, Session};
use v2_risk_contracts::{PlanFigures, RuleId, RuleOutcome, VerdictClass};
use v2_risk_engine::{EntryRiskContext, assess_entry};
use v2_runtime_core::KillSwitch;

/// Entry Risk outcome of one candidate.
pub(crate) struct EntryDecision {
    pub class: VerdictClass,
    pub blocked_by: Option<(RuleId, RuleOutcome)>,
    /// True when every blocking rule is a limit breaker (daily or weekly).
    pub breakers_only: bool,
}

pub(crate) fn entry_class(
    session: &mut Session,
    figures: &PlanFigures,
    view: &EntryView<'_>,
) -> EntryDecision {
    let context = EntryRiskContext {
        now_us: session.now_us,
        kill_switch: KillSwitch::Armed,
        session_open: true,
        book_age_us: view.book_age_us,
        stale_after_us: 3_000_000,
        book_valid: view.book_valid,
        spread_bps: view.spread_bps,
        max_spread_bps: 10.0,
        cost_plan: Some((figures, Ok(()))),
        limits: session.terms.limits,
        max_notional_quote: session.terms.max_notional_quote,
        stop_distance_bps: session.terms.stop_distance_bps,
        liquidation_distance_bps: Some(LIQUIDATION_DISTANCE_BPS),
        liquidation_floor_multiple: TIER0.liquidation_floor_multiple,
        open_positions: 0,
        max_concurrent_positions: 1,
        ledger: session.ledger.snapshot(session.now_us),
        breakers: session.breakers,
        path_authority: false,
        net_utility: None,
        minimum_expected_utility_bps: 0.5,
        uncertainty_lambda: 1.0,
    };
    let assessment = assess_entry(&context);
    // The only rule allowed to be missing in shadow is the economic one:
    // calibrated first-passage authority does not exist yet.
    let mut blocking = RuleId::ALL
        .into_iter()
        .filter(|rule| *rule != RuleId::NetUtility)
        .map(|rule| (rule, assessment.outcome(rule)))
        .filter(|(_, outcome)| {
            matches!(
                outcome,
                RuleOutcome::Veto { .. } | RuleOutcome::NotEvaluated { .. }
            )
        });
    // The first blocking rule in table order is the one reported.
    let blocked_by = blocking.next();
    let is_breaker = |rule| matches!(rule, RuleId::DailyBreaker | RuleId::WeeklyBreaker);
    let breakers_only = blocked_by.is_some_and(|(rule, _)| is_breaker(rule))
        && blocking.all(|(rule, _)| is_breaker(rule));
    let class = match (assessment.class, blocked_by) {
        (VerdictClass::Unavailable, Some(_)) => VerdictClass::Vetoed,
        (class, _) => class,
    };
    EntryDecision {
        class,
        blocked_by,
        breakers_only,
    }
}
