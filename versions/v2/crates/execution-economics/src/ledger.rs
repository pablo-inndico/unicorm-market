//! Per-position cost ledger: realized entry and exit costs, counted once.
use crate::exit_cost;
use v2_risk_contracts::{CostUnavailable, ExitLeg, FeeSchedule, LegCost, LegLiquidity};
use v2_runtime_core::{BaseQuantity, PriceQuotePerBase, QuoteAmount};

const QUANTITY_EPSILON: f64 = 1e-12;

/// Planned-versus-realized comparison of one cost figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reconciliation {
    WithinTolerance,
    Diverged { excess_quote: QuoteAmount },
}

/// Realized costs of one position, using the fee schedule of its original plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionCostLedger {
    fees: FeeSchedule,
    open_quantity: BaseQuantity,
    entry_fee_quote: QuoteAmount,
    exit_fee_quote: QuoteAmount,
    exit_half_spread_quote: QuoteAmount,
    exit_impact_quote: QuoteAmount,
}

impl PositionCostLedger {
    /// Opens the ledger at the entry fill. The entry fee is paid here, once.
    pub fn open(
        fees: FeeSchedule,
        quantity: BaseQuantity,
        entry_price: PriceQuotePerBase,
        entry_liquidity: LegLiquidity,
    ) -> Result<Self, CostUnavailable> {
        // Entry spread and impact are part of the fill price, not of this ledger.
        let fee_only = ExitLeg {
            quantity,
            reference_price: entry_price,
            liquidity: LegLiquidity::Maker,
            spread_bps: None,
            impact: v2_risk_contracts::DepthImpact::Unavailable,
        };
        let notional = exit_cost(&fee_only, &fees)?.notional_quote;
        Ok(Self {
            fees,
            open_quantity: quantity,
            entry_fee_quote: fees.rate(entry_liquidity) * notional,
            exit_fee_quote: 0.0,
            exit_half_spread_quote: 0.0,
            exit_impact_quote: 0.0,
        })
    }
    /// Records a full or partial exit fill on its own notional. A rejected
    /// fill leaves the ledger unchanged.
    pub fn record_exit(&mut self, leg: &ExitLeg) -> Result<LegCost, CostUnavailable> {
        let cost = exit_cost(leg, &self.fees)?;
        if leg.quantity > self.open_quantity + QUANTITY_EPSILON {
            return Err(CostUnavailable::InvalidQuantity);
        }
        self.open_quantity = (self.open_quantity - leg.quantity).max(0.0);
        self.exit_fee_quote += cost.fee_quote;
        self.exit_half_spread_quote += cost.half_spread_quote;
        self.exit_impact_quote += cost.impact_quote;
        Ok(cost)
    }
    /// Hold-or-exit value: E[remaining return] - exit cost - uncertainty
    /// penalty. The entry fee is sunk and does not appear.
    pub fn remaining_net_value(
        &self,
        expected_remaining_return_quote: QuoteAmount,
        exit: &LegCost,
        uncertainty_penalty_quote: QuoteAmount,
    ) -> QuoteAmount {
        expected_remaining_return_quote - exit.total_quote() - uncertainty_penalty_quote
    }
    pub fn fees(&self) -> &FeeSchedule {
        &self.fees
    }
    pub fn open_quantity(&self) -> BaseQuantity {
        self.open_quantity
    }
    pub fn entry_fee_quote(&self) -> QuoteAmount {
        self.entry_fee_quote
    }
    pub fn exit_fee_quote(&self) -> QuoteAmount {
        self.exit_fee_quote
    }
    /// Every realized cost of the position, entry fee included once.
    pub fn realized_cost_quote(&self) -> QuoteAmount {
        self.entry_fee_quote
            + self.exit_fee_quote
            + self.exit_half_spread_quote
            + self.exit_impact_quote
    }
}

/// Compares a planned cost with its realized value.
///
/// Tolerance (doc 07): the larger of 0.1 bps of the notional and 0.01 quote.
/// A non-finite input always diverges.
pub fn reconcile(
    planned_quote: QuoteAmount,
    realized_quote: QuoteAmount,
    notional_quote: QuoteAmount,
) -> Reconciliation {
    let tolerance = (notional_quote.abs() * 0.1 / 10_000.0).max(0.01);
    let difference = (planned_quote - realized_quote).abs();
    if difference.is_finite() && difference <= tolerance {
        Reconciliation::WithinTolerance
    } else {
        Reconciliation::Diverged {
            excess_quote: difference - tolerance,
        }
    }
}
