//! Identity, expiry and atomicity of `CandidateCostPlan` over real owners.
#[path = "../../../fixtures/baseline-input.rs"]
mod inputs;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_execution_economics::build_cost_plan;
use v2_risk_contracts::*;

struct ZeroImpact;
impl ImpactSource for ZeroImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.0 }
    }
}

fn intent() -> Arc<BarrierIntent> {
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

fn request(intent: &Arc<BarrierIntent>) -> CostPlanRequest<'static> {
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

#[test]
fn plan_retains_the_same_settings_and_intent_objects() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    assert!(Arc::ptr_eq(plan.settings(), intent.settings()));
    assert!(Arc::ptr_eq(plan.intent(), &intent));
    let f = plan.figures();
    // Notional = capital x exposure x leverage of these Settings, nothing else.
    assert!((f.entry_notional_quote - 2_500.0).abs() < 1e-9);
    assert!((f.quantity - 0.25).abs() < 1e-12);
    assert_eq!(f.origin_spread_bps, 2.0);
    assert_eq!(f.funding_reason, FundingReason::NotCrossed);
    assert!(plan.worst_case_loss_quote() <= plan.loss_budget_quote());
    assert!(plan.loss_slack_quote() >= 0.0);
    assert_eq!(plan.expires_at_us(), inputs::NOW + 1000);
    assert_eq!(plan.policy_version(), COST_PLAN_POLICY_VERSION);
}

#[test]
fn plan_rejects_foreign_settings_with_equal_values() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    let origin = intent.reference_source().current.clone();
    assert_eq!(
        plan.validate(intent.settings(), &intent, &origin, inputs::NOW),
        Ok(())
    );
    let copy = Arc::new((**intent.settings()).clone());
    assert_eq!(*copy, **intent.settings());
    assert_eq!(
        plan.validate(&copy, &intent, &origin, inputs::NOW),
        Err(PlanValidationError::ForeignSettings)
    );
    let mut foreign = request(&intent);
    foreign.settings = copy;
    assert_eq!(
        build_cost_plan(&foreign).unwrap_err(),
        PlanBuildError::ForeignSettings
    );
}

#[test]
fn plan_rejects_foreign_intent_with_equal_values() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    let origin = intent.reference_source().current.clone();
    let copy = Arc::new((*intent).clone());
    assert_eq!(
        plan.validate(intent.settings(), &copy, &origin, inputs::NOW),
        Err(PlanValidationError::ForeignIntent)
    );
}

#[test]
fn plan_rejects_reuse_after_expiry_and_validate_does_not_renew_expiry() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    let origin = intent.reference_source().current.clone();
    let settings = intent.settings();
    let expiry = plan.expires_at_us();
    assert_eq!(plan.validate(settings, &intent, &origin, expiry), Ok(()));
    assert_eq!(
        plan.expires_at_us(),
        expiry,
        "a successful validate renews nothing"
    );
    assert_eq!(
        plan.validate(settings, &intent, &origin, expiry + 1),
        Err(PlanValidationError::Expired)
    );
    assert_eq!(
        plan.validate(settings, &intent, &origin, inputs::NOW - 1),
        Err(PlanValidationError::TimeBeforeConstruction)
    );
}

#[test]
fn plan_rejects_changed_origin_generation_or_sequence() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    for edit in [
        |w: &mut SourceWatermark| w.generation += 1,
        |w: &mut SourceWatermark| w.sequence += 1,
    ] {
        let mut origin = intent.reference_source().current.clone();
        edit(&mut origin);
        assert_eq!(
            plan.validate(intent.settings(), &intent, &origin, inputs::NOW),
            Err(PlanValidationError::OriginChanged)
        );
    }
}

#[test]
fn plan_is_unchanged_by_validate() {
    let intent = intent();
    let plan = build_cost_plan(&request(&intent)).unwrap();
    let before = (*plan.figures(), plan.built_at_us(), plan.expires_at_us());
    let origin = intent.reference_source().current.clone();
    let _ = plan.validate(intent.settings(), &intent, &origin, inputs::NOW);
    let _ = plan.validate(intent.settings(), &intent, &origin, inputs::NOW + 5_000);
    assert_eq!(
        before,
        (*plan.figures(), plan.built_at_us(), plan.expires_at_us())
    );
}

#[test]
fn build_over_real_owners_is_all_or_nothing() {
    let intent = intent();
    let fail = |edit: &dyn Fn(&mut CostPlanRequest<'static>)| {
        let mut r = request(&intent);
        edit(&mut r);
        build_cost_plan(&r).unwrap_err()
    };
    // Operator margin range 100-500 rejects the V1-era default capital.
    assert_eq!(
        fail(&|r| r.limits = OperatorLimits::default()),
        PlanBuildError::MarginOutOfRange
    );
    assert_eq!(
        fail(&|r| r.funding = FundingView::Unknown),
        PlanBuildError::FundingUnavailable
    );
    assert_eq!(
        fail(&|r| r.funding = FundingView::NextMark {
            at_us: inputs::NOW + 1,
            rate: None
        }),
        PlanBuildError::FundingUnavailable
    );
    assert_eq!(
        fail(&|r| r.available_bytes = 0),
        PlanBuildError::CapacityExceeded
    );
    assert_eq!(
        fail(&|r| r.now_us = inputs::NOW + 1_001),
        PlanBuildError::InvalidIntent
    );
    assert_eq!(
        fail(&|r| r.filters = None),
        PlanBuildError::InstrumentFiltersUnavailable
    );
    assert_eq!(
        fail(&|r| r.size_scale = 1.5),
        PlanBuildError::InvalidSizeScale
    );
}

#[test]
fn crossed_funding_mark_with_known_rate_is_charged_once() {
    let intent = intent();
    let mut r = request(&intent);
    r.funding = FundingView::NextMark {
        at_us: inputs::NOW + 1,
        rate: Some(0.000_1),
    };
    let plan = build_cost_plan(&r).unwrap();
    let f = plan.figures();
    assert_eq!(f.funding_reason, FundingReason::Crossed);
    assert!((f.stop.funding_quote - 0.000_1 * f.entry_notional_quote).abs() < 1e-9);
}
