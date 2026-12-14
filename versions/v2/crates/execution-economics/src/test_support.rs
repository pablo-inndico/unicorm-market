#![cfg(test)]
use v2_risk_contracts::{
    DepthImpact, FeeProfileSource, FeeSchedule, ImpactQuery, ImpactSource, InstrumentFilters,
    LegPolicy, OperatorLimits, TradeSide,
};

pub const FEES: FeeSchedule = FeeSchedule {
    maker_bps: 2.0,
    taker_bps: 5.0,
    source: FeeProfileSource::SessionConfiguration,
};
pub const NO_IMPACT: DepthImpact = DepthImpact::Available { quote: 0.0 };

pub struct FixedImpact(pub DepthImpact);
impl ImpactSource for FixedImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        self.0
    }
}

pub fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual} expected {expected} tolerance {tolerance}"
    );
}

/// Deterministic generator for property tests (fixed seed, no clock).
pub struct Lcg(pub u64);
impl Lcg {
    pub fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}

/// Doc 03, section 7: long BTCUSDT perpetual.
pub fn golden_terms() -> crate::PlanTerms {
    crate::PlanTerms {
        capital_quote: 1_200.0,
        exposure_fraction: 0.25,
        leverage: 10.0,
        max_notional_quote: 5_000.0,
        loss_fraction: 0.006_25,
        side: TradeSide::Long,
        origin_midpoint: 100_000.0,
        target_distance_bps: 30.0,
        stop_distance_bps: 16.0,
        size_scale: 1.0,
        fees: FEES,
        legs: LegPolicy::default(),
        limits: OperatorLimits::default(),
        filters: Some(InstrumentFilters {
            quantity_step: 0.001,
            min_quantity: 0.001,
            min_notional_quote: 100.0,
        }),
        origin_spread_bps: Some(0.01),
        crossed_funding_rate: None,
    }
}
