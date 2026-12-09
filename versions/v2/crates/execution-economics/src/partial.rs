//! Partial exits (E3): venue-step rounding and break-even stop of the remainder.
use v2_risk_contracts::{DepthImpact, FeeSchedule, InstrumentFilters, LegLiquidity, TradeSide};
use v2_runtime_core::{BaseQuantity, BasisPoints, Fraction, PriceQuotePerBase, QuoteAmount};

/// Quantities of one partial exit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartialSplit {
    pub close_quantity: BaseQuantity,
    pub remainder_quantity: BaseQuantity,
}

const STEP_EPSILON: f64 = 1e-9;

/// Rounds a partial fraction down to the venue step. `None` when either the
/// closed part or the remainder would break the venue minimums: the partial
/// is then skipped, never rounded up.
pub fn split_partial(
    open_quantity: BaseQuantity,
    fraction: Fraction,
    price: PriceQuotePerBase,
    filters: &InstrumentFilters,
) -> Option<PartialSplit> {
    let valid = |v: f64| v.is_finite() && v > 0.0;
    if !valid(open_quantity) || !valid(price) || !valid(filters.quantity_step) {
        return None;
    }
    if !(fraction > 0.0 && fraction < 1.0) {
        return None;
    }
    let steps = (open_quantity * fraction / filters.quantity_step + STEP_EPSILON).floor();
    let close_quantity = steps * filters.quantity_step;
    let remainder_quantity = open_quantity - close_quantity;
    let tradable = |quantity: f64| {
        quantity >= filters.min_quantity - STEP_EPSILON
            && quantity * price >= filters.min_notional_quote - STEP_EPSILON
    };
    (tradable(close_quantity) && tradable(remainder_quantity)).then_some(PartialSplit {
        close_quantity,
        remainder_quantity,
    })
}

/// Break-even stop price of the remainder: entry price plus the remainder's
/// share of the entry fee and its taker exit cost at that price.
///
/// With `c = taker rate + half spread`, `F` the entry fee of the remainder,
/// `I` its depth impact and `q` its quantity, solving
/// `s q (p - e) = F + c q p + I` gives `p = (e + s (F + I) / q) / (1 - s c)`.
/// `None` when a required input is missing: a missing cost is never zero.
pub fn breakeven_price(
    side: TradeSide,
    entry_price: PriceQuotePerBase,
    remainder_quantity: BaseQuantity,
    entry_fee_of_remainder_quote: QuoteAmount,
    spread_bps: Option<BasisPoints>,
    impact: DepthImpact,
    fees: &FeeSchedule,
) -> Option<PriceQuotePerBase> {
    let DepthImpact::Available { quote: impact } = impact else {
        return None;
    };
    let spread = spread_bps?;
    let inputs = [
        entry_price,
        remainder_quantity,
        entry_fee_of_remainder_quote,
        spread,
        impact,
    ];
    if !fees.is_valid() || inputs.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return None;
    }
    if remainder_quantity <= 0.0 || entry_price <= 0.0 {
        return None;
    }
    let sign = side.sign();
    let rate = fees.rate(LegLiquidity::Taker) + spread / 2.0 / 10_000.0;
    let fixed = (entry_fee_of_remainder_quote + impact) / remainder_quantity;
    let price = (entry_price + sign * fixed) / (1.0 - sign * rate);
    (price.is_finite() && price > 0.0).then_some(price)
}
