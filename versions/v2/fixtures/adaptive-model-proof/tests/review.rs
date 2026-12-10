mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn superseded_required_sources_never_supply_adaptive_origins() {
    let s = settings();
    for owner in [
        InputOwner::Context,
        InputOwner::ExecutedFlow,
        InputOwner::Liquidity,
    ] {
        let mut rows = AdaptiveRows::new(s.clone()).unwrap();
        let (input, mut c) = frame(&s, 4_000_000_000, 20, 10000., 1);
        c.sources
            .iter_mut()
            .find(|p| p.owner == owner)
            .unwrap()
            .sequence += 1;
        let _ = rows.observe(input, &c);
        assert!(
            rows.rows().is_empty(),
            "superseded{owner:?} cannot register an origin"
        );
    }
}
#[test]
fn a_superseded_context_cannot_supply_the_maturing_endpoint() {
    let s = settings();
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let start = 4_000_000_000;
    let (i, c) = frame(&s, start, 19, 10000., 1);
    rows.observe(i, &c).unwrap();
    let (i, mut c) = frame(
        &s,
        start + s.candidate().operation_horizon_us,
        20,
        10010.,
        1,
    );
    c.sources[0].sequence = 21;
    assert!(rows.observe(i, &c).is_err());
    assert!(matches!(
        rows.rows()[0].temporal.state,
        EvaluationLabelState::Excluded(_)
    ));
}
#[test]
fn calibration_and_prediction_use_identical_ordered_native_centers() {
    let s = settings();
    let mut a = artifact(&s, BaselineModel::C1, 1e16);
    a.coefficients[0] = -1e16;
    a.coefficients[1] = 1.;
    a.calibrated_fit = baseline_fit_digest(&a).unwrap();
    let p = prepare_shadow_baseline(a, s, 6, ANALYSIS_TOTAL_BYTES).unwrap();
    let x = [1., 1., 0., 0., 0., 0.];
    let f = NativeLinearFit {
        intercept_bps: 1e16,
        coefficients: [-1e16, 1., 0., 0., 0., 0.],
    };
    assert_eq!(p.shadow_estimate(&x, 6).unwrap().terminal.center_bps, 1.);
    assert_eq!(f.center(x).unwrap(), 1.);
}
fn passing(
    parent: ModelLease,
    candidate: Arc<BaselineEstimator>,
    start: u64,
    y: f64,
) -> CandidateTrial {
    let h = parent.model.settings().candidate().operation_horizon_us;
    let stride = h + 5_000_000;
    let mut t = CandidateTrial::new(parent, candidate, start - 1).unwrap();
    for k in 0..10 {
        let at = start + k * stride;
        t.begin([0.; 6], at, 1).unwrap();
        t.complete(at, if k < 8 { y } else { y + 1. }, at + h, at + h, 1)
            .unwrap();
    }
    assert_eq!(t.decision(), TrialDecision::Promote);
    t
}
#[test]
fn inner_prepared_artifact_leases_continue_to_consume_version_credit() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let first = r.lease(&s, 7).unwrap();
    let held = first.model.artifact().clone();
    let weak = Arc::downgrade(&held);
    let t = passing(first.clone(), model(&s, BaselineModel::C1, 1.), 10, 1.);
    let next = r.promote(&t, t.completed_at().unwrap()).unwrap();
    let start = t.completed_at().unwrap() + 1;
    drop(t);
    drop(first);
    let t = passing(next, model(&s, BaselineModel::C1, 2.), start, 2.);
    assert!(
        r.promote(&t, t.completed_at().unwrap()).is_err(),
        "inner model allocation is still leased"
    );
    drop(held);
    r.promote(&t, t.completed_at().unwrap()).unwrap();
    assert!(weak.upgrade().is_none());
}
#[test]
fn the_training_seal_cannot_move_behind_an_already_observed_clock() {
    let s = settings();
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let start = 4_000_000_000;
    let cadence = s.operation_profile().policy.decision_cadence_us;
    for k in 0..520 {
        let (i, c) = frame(&s, start + k * cadence, k + 20, 10000. + k as f64, 1);
        rows.observe(i, &c).unwrap();
    }
    let last = start + 519 * cadence;
    rows.advance(last + 1_000_000).unwrap();
    assert!(rows.train(1, || last + 500_000).is_err());
}
