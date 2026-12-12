//! The policy and the plan terms of a decision, built from the accepted
//! execution settings. Values, never session state: the terms of one
//! decision are built once and handed to the port by value.
use v2_execution_economics::PlanTerms;
use v2_operation_settings::ExecutionSettings;
use v2_risk_contracts::{
    FeeProfileSource, FeeSchedule, InstrumentFilters, LegLiquidity, LegPolicy, OperatorLimits,
    TradeSide,
};
use v2_risk_simulation::EntryPolicy;
use v2_runtime_core::{BasisPoints, PriceQuotePerBase};

/// The thresholds Entry Risk is asked with.
#[must_use]
pub fn entry_policy(keys: &ExecutionSettings) -> EntryPolicy {
    EntryPolicy {
        stale_after_us: keys.stale_after_us,
        max_spread_bps: keys.max_spread_bps,
        minimum_expected_utility_bps: keys.minimum_expected_utility_bps,
        uncertainty_lambda: keys.uncertainty_lambda,
        liquidation_distance_bps: keys.liquidation_distance_bps,
        liquidation_floor_multiple: keys.liquidation_floor_multiple,
        max_concurrent_positions: keys.max_concurrent_positions,
    }
}

/// The terms the session is opened with: those of a decision before its
/// side, price and barriers are known. A taker entry is the only fill
/// the public book can prove.
#[must_use]
pub fn session_terms(keys: &ExecutionSettings) -> PlanTerms {
    PlanTerms {
        capital_quote: keys.capital_quote,
        exposure_fraction: keys.exposure_fraction,
        leverage: keys.leverage,
        max_notional_quote: keys.max_notional_quote,
        loss_fraction: keys.loss_fraction,
        side: TradeSide::Long,
        origin_midpoint: 0.0,
        target_distance_bps: 0.0,
        stop_distance_bps: 0.0,
        size_scale: 1.0,
        fees: FeeSchedule {
            maker_bps: keys.maker_fee_bps,
            taker_bps: keys.taker_fee_bps,
            source: FeeProfileSource::SessionConfiguration,
        },
        legs: LegPolicy {
            entry: LegLiquidity::Taker,
            ..LegPolicy::default()
        },
        limits: OperatorLimits::default(),
        filters: Some(InstrumentFilters {
            quantity_step: keys.quantity_step,
            min_quantity: keys.min_quantity,
            min_notional_quote: keys.min_notional_quote,
        }),
        origin_spread_bps: None,
        crossed_funding_rate: None,
    }
}

/// Where and how far one decision would trade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub side: TradeSide,
    pub midpoint: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    pub target_bps: BasisPoints,
    pub stop_bps: BasisPoints,
}

/// The terms of one decision: the session terms with its placement.
#[must_use]
pub fn plan_terms(keys: &ExecutionSettings, placement: &Placement) -> PlanTerms {
    PlanTerms {
        side: placement.side,
        origin_midpoint: placement.midpoint,
        origin_spread_bps: Some(placement.spread_bps),
        target_distance_bps: placement.target_bps,
        stop_distance_bps: placement.stop_bps,
        ..session_terms(keys)
    }
}
