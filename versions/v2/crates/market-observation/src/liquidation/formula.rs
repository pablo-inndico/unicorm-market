use super::{LiquidationDetails, LiquidationQuantityUnit};
use crate::{LimitationSet, MarketFamily, ObservationHeader};
use v2_runtime_core::{QuoteAmount, quote_notional};

/// Distinguishes invalid raw shape, unsupported units and computed overflow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationFormulaError {
    InvalidFact,
    UnsupportedQuantity,
    ArithmeticOverflow,
}

/// Observed cumulative snapshot amount, never unique executed volume.
pub fn observed_snapshot_notional(
    fact: &LiquidationDetails,
    header: &ObservationHeader,
) -> Result<QuoteAmount, LiquidationFormulaError> {
    if !fact.matches_header(header)
        || LimitationSet::from_codes(header.limitations.iter()) != header.limitations
    {
        return Err(LiquidationFormulaError::InvalidFact);
    }
    if header.sample.source.market_family != MarketFamily::UsdM
        || fact.quantity_unit != LiquidationQuantityUnit::BaseAsset
    {
        return Err(LiquidationFormulaError::UnsupportedQuantity);
    }
    if fact.filled_quantity == 0.0 {
        return Ok(0.0);
    }
    quote_notional(fact.average_price, fact.filled_quantity)
        .map_err(|_| LiquidationFormulaError::ArithmeticOverflow)
}

#[cfg(test)]
#[path = "formula_spec.rs"]
mod spec;
