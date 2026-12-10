//! Per-route cost arithmetic. Each cost appears once, in quote currency.
use crate::{PlanTerms, exit_cost};
use v2_risk_contracts::{
    CostUnavailable, DepthImpact, ExitLeg, FundingReason, ImpactQuery, ImpactSource, LegCost,
    LegLiquidity, PlanBuildError, PlanFigures, RouteCost, TimeoutRouteCost, TradeSide,
};
use v2_runtime_core::{BaseQuantity, BasisPoints, PriceQuotePerBase, QuoteAmount};

/// Barrier prices measured from the origin midpoint.
pub(crate) struct Prices {
    pub target: PriceQuotePerBase,
    pub stop: PriceQuotePerBase,
}

impl Prices {
    /// `p_T = m (1 + s d_T / 10^4)`, `p_S = m (1 - s d_S / 10^4)`.
    pub fn new(t: &PlanTerms) -> Self {
        let s = t.side.sign();
        Self {
            target: t.origin_midpoint * (1.0 + s * t.target_distance_bps / 10_000.0),
            stop: t.origin_midpoint * (1.0 - s * t.stop_distance_bps / 10_000.0),
        }
    }
}

fn signed_funding_rate(t: &PlanTerms) -> f64 {
    // A positive rate is paid by longs and received by shorts.
    t.crossed_funding_rate
        .map_or(0.0, |rate| rate * t.side.sign())
}

/// `l_S`: worst-case loss per unit of entry notional on the stop route,
/// before depth impact (which is known only for a concrete quantity).
pub(crate) fn stop_loss_fraction(t: &PlanTerms, spread: BasisPoints, p: &Prices) -> f64 {
    let half = spread / 2.0 / 10_000.0;
    let entry = t.fees.rate(t.legs.entry)
        + if t.legs.entry == LegLiquidity::Taker {
            half
        } else {
            0.0
        };
    let exit = (t.fees.rate(LegLiquidity::Taker) + half) * (p.stop / t.origin_midpoint);
    t.stop_distance_bps / 10_000.0 + entry + exit + signed_funding_rate(t)
}

struct Entry {
    notional: QuoteAmount,
    fee: QuoteAmount,
    half_spread: QuoteAmount,
    impact: QuoteAmount,
    funding: QuoteAmount,
}

fn unavailable(reason: CostUnavailable) -> PlanBuildError {
    match reason {
        CostUnavailable::FootprintUnavailable => PlanBuildError::FootprintUnavailable,
        CostUnavailable::SpreadUnavailable => PlanBuildError::SpreadUnavailable,
        CostUnavailable::InvalidFeeSchedule => PlanBuildError::MissingFeeSchedule,
        _ => PlanBuildError::NonFinite,
    }
}

fn leg(
    t: &PlanTerms,
    spread: BasisPoints,
    quantity: BaseQuantity,
    price: PriceQuotePerBase,
    liquidity: LegLiquidity,
    is_entry: bool,
    impact: &dyn ImpactSource,
) -> Result<LegCost, PlanBuildError> {
    let buys_base = (t.side == TradeSide::Long) == is_entry;
    let impact = match liquidity {
        LegLiquidity::Maker => DepthImpact::Unavailable,
        LegLiquidity::Taker => impact.taker_impact(ImpactQuery {
            quantity,
            reference_price: price,
            buys_base,
        }),
    };
    let leg = ExitLeg {
        quantity,
        reference_price: price,
        liquidity,
        spread_bps: Some(spread),
        impact,
    };
    exit_cost(&leg, &t.fees).map_err(unavailable)
}

fn route(
    t: &PlanTerms,
    entry: &Entry,
    exit: &LegCost,
    price: PriceQuotePerBase,
    quantity: BaseQuantity,
) -> RouteCost {
    let half_spread_quote = entry.half_spread + exit.half_spread_quote;
    let impact_quote = entry.impact + exit.impact_quote;
    let total_cost_quote =
        entry.fee + exit.fee_quote + half_spread_quote + impact_quote + entry.funding;
    let gross_quote = t.side.sign() * quantity * (price - t.origin_midpoint);
    let net_quote = gross_quote - total_cost_quote;
    RouteCost {
        exit_liquidity: exit.liquidity,
        exit_price: price,
        exit_notional_quote: exit.notional_quote,
        entry_fee_quote: entry.fee,
        exit_fee_quote: exit.fee_quote,
        half_spread_quote,
        impact_quote,
        funding_quote: entry.funding,
        total_cost_quote,
        total_cost_bps: total_cost_quote / entry.notional * 10_000.0,
        gross_quote,
        net_quote,
        net_bps: net_quote / entry.notional * 10_000.0,
    }
}

/// Complete figures for one concrete quantity.
pub(crate) fn figures(
    t: &PlanTerms,
    spread: BasisPoints,
    p: &Prices,
    quantity: BaseQuantity,
    budget: QuoteAmount,
    impact: &dyn ImpactSource,
) -> Result<PlanFigures, PlanBuildError> {
    let m = t.origin_midpoint;
    let entry_leg = leg(t, spread, quantity, m, t.legs.entry, true, impact)?;
    let entry = Entry {
        notional: entry_leg.notional_quote,
        fee: entry_leg.fee_quote,
        half_spread: entry_leg.half_spread_quote,
        impact: entry_leg.impact_quote,
        funding: signed_funding_rate(t) * entry_leg.notional_quote,
    };
    let exit = |price, liquidity| leg(t, spread, quantity, price, liquidity, false, impact);
    let target = route(
        t,
        &entry,
        &exit(p.target, t.legs.target)?,
        p.target,
        quantity,
    );
    // The protective stop is a market order: always taker, never configurable.
    let stop = route(
        t,
        &entry,
        &exit(p.stop, LegLiquidity::Taker)?,
        p.stop,
        quantity,
    );
    let timeout_at = |price| -> Result<QuoteAmount, PlanBuildError> {
        Ok(route(t, &entry, &exit(price, t.legs.timeout)?, price, quantity).total_cost_quote)
    };
    let cost_at_reference_quote = timeout_at(m)?;
    let timeout = TimeoutRouteCost {
        exit_liquidity: t.legs.timeout,
        cost_at_reference_quote,
        cost_at_stop_quote: timeout_at(p.stop)?,
        cost_at_target_quote: timeout_at(p.target)?,
        cost_at_reference_bps: cost_at_reference_quote / entry.notional * 10_000.0,
    };
    let figures = PlanFigures {
        side: t.side,
        origin_midpoint: m,
        origin_spread_bps: spread,
        quantity,
        entry_notional_quote: entry.notional,
        margin_used_quote: entry.notional / t.leverage,
        effective_leverage: t.leverage,
        target,
        stop,
        timeout,
        worst_case_loss_quote: -stop.net_quote,
        loss_budget_quote: budget,
        fees: t.fees,
        legs: t.legs,
        funding_reason: if t.crossed_funding_rate.is_some() {
            FundingReason::Crossed
        } else {
            FundingReason::NotCrossed
        },
        adverse_selection_measured: false,
    };
    if !figures.worst_case_loss_quote.is_finite() || !target.net_quote.is_finite() {
        return Err(PlanBuildError::NonFinite);
    }
    Ok(figures)
}
