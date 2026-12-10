//! Shared real-owner fixtures for the plan and verdict integration tests.
#![allow(dead_code)]
use super::inputs;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_risk_contracts::*;

struct ZeroImpact;
impl ImpactSource for ZeroImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.0 }
    }
}

pub fn intent() -> Arc<BarrierIntent> {
    let (input, c) = inputs::fixture();
    let horizon = input.settings.candidate().operation_horizon_us;
    let request = Arc::new(BarrierRequest {
        schema_version: 1,
        policy_version: PAYOFF_POLICY_VERSION.into(),
        input,
        side: BarrierSide::Long,
        reference: BarrierReference::Midpoint,
        target_distance_bps: 20.,
        stop_distance_bps: 10.,
        horizon: ForecastHorizon::ElapsedTime {
            duration_us: horizon,
        },
        expires_at_us: inputs::NOW + 1000,
    });
    Arc::new(BarrierIntent::from_request(request, &c).unwrap())
}

pub fn request(intent: &Arc<BarrierIntent>) -> CostPlanRequest<'static> {
    CostPlanRequest {
        settings: intent.settings().clone(),
        intent: intent.clone(),
        size_scale: 1.0,
        fees: FeeSchedule {
            maker_bps: 2.0,
            taker_bps: 5.0,
            source: FeeProfileSource::SessionConfiguration,
        },
        legs: LegPolicy::default(),
        // The fixture Settings carry the V1-era 10,000 capital: margin 2,500.
        limits: OperatorLimits {
            max_margin_quote: 5_000.0,
            ..OperatorLimits::default()
        },
        filters: Some(InstrumentFilters {
            quantity_step: 0.001,
            min_quantity: 0.001,
            min_notional_quote: 100.0,
        }),
        funding: FundingView::NextMark {
            at_us: inputs::NOW + 86_400_000_000,
            rate: None,
        },
        impact: &ZeroImpact,
        now_us: inputs::NOW,
        available_bytes: 4_096,
    }
}
