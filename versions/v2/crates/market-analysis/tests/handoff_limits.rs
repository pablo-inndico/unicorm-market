#[path = "handoff_common/mod.rs"]
mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn intent(input: Arc<AnalysisInputView>, c: &AnalysisReadContext) -> Arc<BarrierIntent> {
    let r = Arc::new(BarrierRequest {
        schema_version: 1,
        policy_version: PAYOFF_POLICY_VERSION.into(),
        horizon: ForecastHorizon::ElapsedTime {
            duration_us: c.settings.candidate().operation_horizon_us,
        },
        side: BarrierSide::Long,
        reference: BarrierReference::Midpoint,
        target_distance_bps: 20.,
        stop_distance_bps: 10.,
        expires_at_us: c.as_of_us + 1000,
        input,
    });
    Arc::new(BarrierIntent::from_request(r, c).unwrap())
}
#[test]
fn payoff_intent_and_source_must_retain_the_same_original_input_arc() {
    let f = missing_economics();
    let copied = Arc::new((*f.request.source.input).clone());
    let i = intent(copied, &f.context);
    let p =
        Arc::new(PayoffAuthoritySnapshot::assess(Some(&i), None, None, None, &f.context).unwrap());
    let mut r = (*f.request).clone();
    r.payoff = p;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::MissingProvenance
    );
}
#[test]
fn payoff_expiry_is_the_earlier_delivery_lease_and_does_not_move_on_fanout() {
    let f = missing_economics();
    let i = intent(f.request.source.input.clone(), &f.context);
    let p =
        Arc::new(PayoffAuthoritySnapshot::assess(Some(&i), None, None, None, &f.context).unwrap());
    let mut r = (*f.request).clone();
    r.payoff = p;
    let r = Arc::new(r);
    let h = prepare_analysis_handoff(r.clone(), None, None, &f.context).unwrap();
    assert_eq!(h.expires_at_us(), Some(f.context.as_of_us + 1000));
    let risk: Arc<dyn AnalysisHandoffPort> = h.clone();
    let economics = risk.clone();
    assert_eq!(risk.expires_at_us(), economics.expires_at_us());
    let mut c = f.context;
    c.as_of_us += 1001;
    assert_eq!(risk.validate(&r, None, None, &c), Err(InputReason::Stale));
}
#[test]
fn future_payoff_assessment_and_dropped_but_exposed_sections_are_rejected() {
    let f = missing_economics();
    let mut future = f.context.clone();
    future.as_of_us += 1;
    let p = Arc::new(PayoffAuthoritySnapshot::assess(None, None, None, None, &future).unwrap());
    let mut r = (*f.request).clone();
    r.payoff = p;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::FutureInput
    );
    let mut r = (*f.request).clone();
    Arc::make_mut(&mut Arc::make_mut(&mut r.source).explanation).thesis = None;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::MissingProvenance
    );
    let mut r = (*f.request).clone();
    Arc::make_mut(&mut Arc::make_mut(&mut r.source).explanation).opportunity = None;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::MissingProvenance
    );
}
