//! Entry rules: pure functions, one per `RuleId`, each testable alone.
//!
//! Every threshold is an operator limit or a Settings field read from the
//! context. No model output can move one. Risk reads plan numbers and never
//! recomputes a cost.
use crate::EntryRiskContext;
use v2_risk_contracts::{MissingReason, PlanFigures, RuleId, RuleOutcome, VetoReason};
use v2_runtime_core::KillSwitch;

/// Tolerance for loss thresholds expressed as fractions of the margin.
pub(crate) const QUOTE_EPSILON: f64 = 1e-9;

fn gate(vetoes: bool, reason: VetoReason) -> RuleOutcome {
    if vetoes {
        RuleOutcome::Veto { reason }
    } else {
        RuleOutcome::Allow
    }
}

fn with_plan(
    context: &EntryRiskContext<'_>,
    rule: impl FnOnce(&PlanFigures) -> RuleOutcome,
) -> RuleOutcome {
    match context.cost_plan {
        Some((figures, _)) => rule(figures),
        None => RuleOutcome::NotEvaluated {
            reason: MissingReason::CostPlanMissing,
        },
    }
}

fn daily_breaker(c: &EntryRiskContext<'_>) -> RuleOutcome {
    let ledger = &c.ledger;
    let limit = c.breakers.daily_loss_fraction * ledger.reference_margin_quote;
    if !ledger.restored {
        gate(true, VetoReason::LedgerNotRestored)
    } else if ledger.day_stops >= c.breakers.daily_stop_limit {
        gate(true, VetoReason::DailyStopCount)
    } else {
        gate(
            ledger.day_realized_quote <= -limit + QUOTE_EPSILON,
            VetoReason::DailyLossLimit,
        )
    }
}

fn weekly_breaker(c: &EntryRiskContext<'_>) -> RuleOutcome {
    let ledger = &c.ledger;
    let limit = c.breakers.weekly_loss_fraction * ledger.reference_margin_quote;
    if !ledger.restored {
        return gate(true, VetoReason::LedgerNotRestored);
    }
    gate(
        ledger.weekly_latched || ledger.week_realized_quote <= -limit + QUOTE_EPSILON,
        VetoReason::WeeklyLossLimit,
    )
}

/// Evaluates exactly one rule. No rule reads another rule's outcome.
pub fn evaluate_rule(rule: RuleId, context: &EntryRiskContext<'_>) -> RuleOutcome {
    let c = context;
    let missing = |reason| RuleOutcome::NotEvaluated { reason };
    match rule {
        RuleId::KillSwitch => gate(
            c.kill_switch != KillSwitch::Armed,
            VetoReason::KillSwitchNotArmed,
        ),
        RuleId::Session => gate(!c.session_open, VetoReason::SessionClosed),
        RuleId::StaleData => match c.book_age_us {
            Some(age) => gate(age > c.stale_after_us, VetoReason::DataStale),
            None => missing(MissingReason::BookAgeUnknown),
        },
        RuleId::BookValidity => gate(!c.book_valid, VetoReason::BookInvalid),
        RuleId::Spread => match c.spread_bps {
            Some(spread) if spread.is_finite() => {
                gate(spread > c.max_spread_bps, VetoReason::SpreadAboveLimit)
            }
            _ => missing(MissingReason::SpreadUnknown),
        },
        RuleId::CostPlanValidity => match c.cost_plan {
            Some((_, Ok(()))) => RuleOutcome::Allow,
            Some((_, Err(error))) => gate(true, VetoReason::CostPlanInvalid(error)),
            None => missing(MissingReason::CostPlanMissing),
        },
        // Defense in depth: the plan already guarantees this by construction.
        // Written so a non-finite loss vetoes.
        RuleId::LossBudget => with_plan(c, |f| {
            let within = f.worst_case_loss_quote <= f.loss_budget_quote;
            gate(!within, VetoReason::LossAboveBudget)
        }),
        RuleId::LeverageCap => with_plan(c, |f| {
            let within = f.effective_leverage <= c.limits.max_leverage;
            gate(!within, VetoReason::LeverageAboveCap)
        }),
        RuleId::MarginRange => with_plan(c, |f| {
            let within = f.margin_used_quote >= c.limits.min_margin_quote
                && f.margin_used_quote <= c.limits.max_margin_quote;
            gate(!within, VetoReason::MarginOutOfRange)
        }),
        RuleId::NotionalCap => with_plan(c, |f| {
            let within = f.entry_notional_quote <= c.max_notional_quote;
            gate(!within, VetoReason::NotionalAboveCap)
        }),
        RuleId::LiquidationDistance => match c.liquidation_distance_bps {
            Some(distance) => gate(
                distance < c.liquidation_floor_multiple * c.stop_distance_bps,
                VetoReason::LiquidationTooClose,
            ),
            None => missing(MissingReason::LiquidationDistanceUnknown),
        },
        RuleId::Concentration => gate(
            c.open_positions >= c.max_concurrent_positions,
            VetoReason::PositionLimitReached,
        ),
        RuleId::DailyBreaker => daily_breaker(c),
        RuleId::WeeklyBreaker => weekly_breaker(c),
        RuleId::ReconciliationBreaker => gate(
            c.ledger.reconciliation_open,
            VetoReason::ReconciliationDiverged,
        ),
        // Calibrated first-passage probabilities do not exist yet (V2-6).
        // Terminal quantiles never imply them, so the rule fails closed.
        RuleId::NetUtility => missing(MissingReason::MissingPathAuthority),
        // Diagnostic only: V1 vetoed on this ratio and blocked 81 % of decisions.
        RuleId::RewardRisk => with_plan(c, |f| RuleOutcome::Informed {
            value: f.target.net_quote / f.stop.net_quote.abs(),
        }),
    }
}
