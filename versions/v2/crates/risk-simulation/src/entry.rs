//! Entry Risk assessment of one shadow candidate.
use crate::{EntryPolicy, EntryView, Session};
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::{NetUtilityInput, PlanFigures, RuleId, RuleOutcome, VerdictClass};
use v2_risk_engine::{EntryRiskContext, assess_entry};
use v2_runtime_core::KillSwitch;

/// Entry Risk outcome of one candidate.
pub(crate) struct EntryDecision {
    pub class: VerdictClass,
    pub blocked_by: Option<(RuleId, RuleOutcome)>,
    /// A limit breaker (daily or weekly) is among the blocking rules.
    pub by_breaker: bool,
    /// The net-utility rule is among the blocking rules.
    pub by_utility: bool,
    /// Any other rule blocks: safety and data vetoes are never measured.
    pub by_other: bool,
    /// Every blocking rule, in table order.
    pub all: Vec<(RuleId, RuleOutcome)>,
}

/// Economics' side of the net-utility rule: turns the plan figures into an
/// expected net utility from calibrated first-passage probabilities.
pub trait UtilitySource {
    /// `None` while no calibrated probability exists for this candidate.
    fn net_utility(&self, figures: &PlanFigures) -> Option<NetUtilityInput>;
}

pub(crate) fn entry_class(
    session: &mut Session,
    terms: &PlanTerms,
    figures: &PlanFigures,
    view: &EntryView<'_>,
    (utility, policy): (Option<&dyn UtilitySource>, &EntryPolicy),
) -> EntryDecision {
    let net_utility = utility.and_then(|source| source.net_utility(figures));
    let context = EntryRiskContext {
        now_us: session.now_us,
        kill_switch: KillSwitch::Armed,
        session_open: true,
        book_age_us: view.book_age_us,
        stale_after_us: policy.stale_after_us,
        book_valid: view.book_valid,
        spread_bps: view.spread_bps,
        max_spread_bps: policy.max_spread_bps,
        cost_plan: Some((figures, Ok(()))),
        limits: terms.limits,
        max_notional_quote: terms.max_notional_quote,
        stop_distance_bps: terms.stop_distance_bps,
        liquidation_distance_bps: Some(policy.liquidation_distance_bps),
        liquidation_floor_multiple: policy.liquidation_floor_multiple,
        open_positions: 0,
        max_concurrent_positions: policy.max_concurrent_positions,
        ledger: session.ledger.snapshot(session.now_us),
        breakers: session.breakers,
        path_authority: net_utility.is_some(),
        net_utility,
        minimum_expected_utility_bps: policy.minimum_expected_utility_bps,
        uncertainty_lambda: policy.uncertainty_lambda,
    };
    let assessment = assess_entry(&context);
    // Without a utility source (the probe shadow) the economic rule is the
    // only one allowed to be missing. With a source it binds like any other.
    let exempt = |rule| rule == RuleId::NetUtility && utility.is_none();
    let blocking = RuleId::ALL
        .into_iter()
        .filter(|rule| !exempt(*rule))
        .map(|rule| (rule, assessment.outcome(rule)))
        .filter(|(_, outcome)| {
            matches!(
                outcome,
                RuleOutcome::Veto { .. } | RuleOutcome::NotEvaluated { .. }
            )
        });
    // The first blocking rule in table order is the one reported.
    let mut blocked_by = None;
    let mut all = Vec::new();
    let (mut by_breaker, mut by_utility, mut by_other) = (false, false, false);
    for (rule, outcome) in blocking {
        blocked_by = blocked_by.or(Some((rule, outcome)));
        all.push((rule, outcome));
        match rule {
            RuleId::DailyBreaker | RuleId::WeeklyBreaker => by_breaker = true,
            RuleId::NetUtility => by_utility = true,
            _ => by_other = true,
        }
    }
    let class = match (assessment.class, blocked_by) {
        (VerdictClass::Unavailable, Some(_)) => VerdictClass::Vetoed,
        (class, _) => class,
    };
    EntryDecision {
        class,
        blocked_by,
        by_breaker,
        by_utility,
        by_other,
        all,
    }
}
