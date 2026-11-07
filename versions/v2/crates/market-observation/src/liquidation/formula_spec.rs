use super::*;
use crate::{MarketFamily, liquidation::LiquidationQuantityUnit, liquidation_spec::fact};

#[test]
fn amount_uses_cumulative_filled_quantity_and_executed_average() {
    let (mut d, h) = fact();
    d.original_quantity = 7.0;
    d.last_filled_quantity = 0.25;
    d.filled_quantity = 2.0;
    d.order_price = 500.0;
    d.average_price = 100.0;
    assert_eq!(observed_snapshot_notional(&d, &h), Ok(200.0));
}

#[test]
fn no_fill_zero_is_observed_only_after_complete_validation() {
    let (mut d, h) = fact();
    d.filled_quantity = 0.0;
    d.last_filled_quantity = 0.0;
    d.average_price = 0.0;
    assert_eq!(observed_snapshot_notional(&d, &h), Ok(0.0));
    for price in [f64::NAN, f64::INFINITY, -1.0] {
        d.average_price = price;
        assert_eq!(
            observed_snapshot_notional(&d, &h),
            Err(LiquidationFormulaError::InvalidFact)
        );
    }
}

#[test]
fn unsupported_contract_unit_header_and_computed_overflow_are_explicit() {
    let (mut d, mut h) = fact();
    h.schema_version = 2;
    assert_eq!(
        observed_snapshot_notional(&d, &h),
        Err(LiquidationFormulaError::InvalidFact)
    );
    h.schema_version = 1;
    h.sample.source.market_family = MarketFamily::CoinM;
    d.quantity_unit = LiquidationQuantityUnit::Contracts;
    assert_eq!(
        observed_snapshot_notional(&d, &h),
        Err(LiquidationFormulaError::UnsupportedQuantity)
    );
    h.sample.source.market_family = MarketFamily::UsdM;
    d.quantity_unit = LiquidationQuantityUnit::BaseAsset;
    d.filled_quantity = f64::MAX;
    d.original_quantity = f64::MAX;
    d.average_price = f64::MAX;
    assert_eq!(
        observed_snapshot_notional(&d, &h),
        Err(LiquidationFormulaError::ArithmeticOverflow)
    );
}

#[test]
fn unknown_quality_bits_cannot_silently_disappear_from_metrics() {
    let (d, mut h) = fact();
    h.limitations = crate::LimitationSet::from_bits((1 << 63) | (1 << 1) | 1);
    assert_eq!(
        observed_snapshot_notional(&d, &h),
        Err(LiquidationFormulaError::InvalidFact)
    );
}
