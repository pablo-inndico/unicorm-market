#![cfg(test)]
use crate::EntryRiskContext;
use v2_risk_contracts::*;
use v2_runtime_core::KillSwitch;

/// Doc 03 golden plan, written by hand: this crate never computes costs.
pub fn golden_figures() -> PlanFigures {
    let fees = FeeSchedule {
        maker_bps: 2.0,
        taker_bps: 5.0,
        source: FeeProfileSource::SessionConfiguration,
    };
    let route = |liquidity, price, exit_fee, half_spread, gross: f64| {
        let total = 0.6 + exit_fee + half_spread;
        RouteCost {
            exit_liquidity: liquidity,
            exit_price: price,
            exit_notional_quote: 0.030 * price,
            entry_fee_quote: 0.6,
            exit_fee_quote: exit_fee,
            half_spread_quote: half_spread,
            impact_quote: 0.0,
            funding_quote: 0.0,
            total_cost_quote: total,
            total_cost_bps: total / 3_000.0 * 10_000.0,
            gross_quote: gross,
            net_quote: gross - total,
            net_bps: (gross - total) / 3_000.0 * 10_000.0,
        }
    };
    PlanFigures {
        side: TradeSide::Long,
        origin_midpoint: 100_000.0,
        origin_spread_bps: 0.01,
        quantity: 0.030,
        entry_notional_quote: 3_000.0,
        margin_used_quote: 300.0,
        effective_leverage: 10.0,
        target: route(LegLiquidity::Maker, 100_300.0, 0.6018, 0.0, 9.0),
        stop: route(LegLiquidity::Taker, 99_840.0, 1.4976, 0.001_497_6, -4.8),
        timeout: TimeoutRouteCost {
            exit_liquidity: LegLiquidity::Taker,
            cost_at_reference_quote: 2.1015,
            cost_at_stop_quote: 2.0991,
            cost_at_target_quote: 2.1060,
            cost_at_reference_bps: 7.0,
        },
        worst_case_loss_quote: 6.899_097_6,
        loss_budget_quote: 7.5,
        fees,
        legs: LegPolicy::default(),
        funding_reason: FundingReason::NotCrossed,
        adverse_selection_measured: false,
    }
}

pub fn clean_ledger() -> LimitLedgerSnapshot {
    LimitLedgerSnapshot {
        restored: true,
        day_stops: 0,
        day_realized_quote: 0.0,
        week_realized_quote: 0.0,
        reference_margin_quote: 300.0,
        weekly_latched: false,
        reconciliation_open: false,
    }
}

/// A candidate every rule allows, except the missing path authority.
pub fn healthy(figures: &PlanFigures) -> EntryRiskContext<'_> {
    EntryRiskContext {
        now_us: 5_000_000,
        kill_switch: KillSwitch::Armed,
        session_open: true,
        book_age_us: Some(100_000),
        stale_after_us: 3_000_000,
        book_valid: true,
        spread_bps: Some(0.01),
        max_spread_bps: 10.0,
        cost_plan: Some((figures, Ok(()))),
        limits: OperatorLimits::default(),
        max_notional_quote: 5_000.0,
        stop_distance_bps: 16.0,
        liquidation_distance_bps: Some(1_000.0),
        liquidation_floor_multiple: 5.0,
        open_positions: 0,
        max_concurrent_positions: 1,
        ledger: clean_ledger(),
        breakers: BreakerPolicy::default(),
        path_authority: false,
        net_utility: None,
        minimum_expected_utility_bps: 0.5,
        uncertainty_lambda: 1.0,
    }
}
