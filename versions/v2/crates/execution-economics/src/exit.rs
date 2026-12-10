//! Cost of exiting an open position, per leg. First piece of the engine.
use v2_risk_contracts::{
    CostUnavailable, DepthImpact, ExitLeg, FeeSchedule, LegCost, LegLiquidity,
};
use v2_runtime_core::{BaseQuantity, BasisPoints, PriceQuotePerBase};

/// Costs of the three ways out of a position, priced with the position's
/// original fee schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExitQuotes {
    pub taker_now: Result<LegCost, CostUnavailable>,
    pub maker: Result<LegCost, CostUnavailable>,
    pub protective_stop: Result<LegCost, CostUnavailable>,
}

/// Prices one exit leg.
///
/// Formula: fee = rate(liquidity) x quantity x leg price. A taker leg also pays
/// (spread / 2) x quantity x leg price and the footprint owner's impact. A
/// maker leg pays neither and needs neither input.
pub fn exit_cost(leg: &ExitLeg, fees: &FeeSchedule) -> Result<LegCost, CostUnavailable> {
    if !fees.is_valid() {
        return Err(CostUnavailable::InvalidFeeSchedule);
    }
    if !leg.quantity.is_finite() || !leg.reference_price.is_finite() {
        return Err(CostUnavailable::NonFinite);
    }
    if leg.quantity <= 0.0 {
        return Err(CostUnavailable::InvalidQuantity);
    }
    if leg.reference_price <= 0.0 {
        return Err(CostUnavailable::InvalidPrice);
    }
    let notional_quote = leg.quantity * leg.reference_price;
    let (half_spread_quote, impact_quote) = match leg.liquidity {
        LegLiquidity::Maker => (0.0, 0.0),
        LegLiquidity::Taker => {
            let spread = leg.spread_bps.ok_or(CostUnavailable::SpreadUnavailable)?;
            let DepthImpact::Available { quote: impact } = leg.impact else {
                return Err(CostUnavailable::FootprintUnavailable);
            };
            if !spread.is_finite() || spread < 0.0 || !impact.is_finite() || impact < 0.0 {
                return Err(CostUnavailable::NonFinite);
            }
            (spread / 2.0 / 10_000.0 * notional_quote, impact)
        }
    };
    let cost = LegCost {
        liquidity: leg.liquidity,
        notional_quote,
        fee_quote: fees.rate(leg.liquidity) * notional_quote,
        half_spread_quote,
        impact_quote,
    };
    if !cost.total_quote().is_finite() {
        return Err(CostUnavailable::NonFinite);
    }
    Ok(cost)
}

/// Prices the protective-stop exit. It is a market order when triggered, so
/// the leg is taker by construction and is not configurable.
pub fn stop_exit_cost(
    quantity: BaseQuantity,
    stop_price: PriceQuotePerBase,
    spread_bps: Option<BasisPoints>,
    impact: DepthImpact,
    fees: &FeeSchedule,
) -> Result<LegCost, CostUnavailable> {
    let leg = ExitLeg {
        quantity,
        reference_price: stop_price,
        liquidity: LegLiquidity::Taker,
        spread_bps,
        impact,
    };
    exit_cost(&leg, fees)
}

/// Prices leaving now as taker, as maker, and through the protective stop.
pub fn exit_quotes(
    quantity: BaseQuantity,
    reference_price: PriceQuotePerBase,
    stop_price: PriceQuotePerBase,
    spread_bps: Option<BasisPoints>,
    impact_now: DepthImpact,
    impact_at_stop: DepthImpact,
    fees: &FeeSchedule,
) -> ExitQuotes {
    let now = |liquidity| ExitLeg {
        quantity,
        reference_price,
        liquidity,
        spread_bps,
        impact: impact_now,
    };
    ExitQuotes {
        taker_now: exit_cost(&now(LegLiquidity::Taker), fees),
        maker: exit_cost(&now(LegLiquidity::Maker), fees),
        protective_stop: stop_exit_cost(quantity, stop_price, spread_bps, impact_at_stop, fees),
    }
}
