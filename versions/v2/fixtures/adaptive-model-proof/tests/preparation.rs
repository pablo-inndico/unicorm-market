mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn internal_shadow_preparation_works_without_fabricating_a_closed_session() {
    let port = SettingsPort::new();
    let s = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    port.open_session().unwrap();
    let a = artifact(&s, BaselineModel::C1, 1.);
    let (digest, expected) = baseline_artifact_identity(&a).unwrap();
    let request = ArtifactLoadRequest {
        settings: s.clone(),
        expected,
        content_digest: digest,
        admission: None,
        as_of_us: 6,
        session_state: SessionState::Open,
        available_bytes: ANALYSIS_TOTAL_BYTES,
    };
    assert!(matches!(
        prepare_baseline(a.clone(), &request),
        Err(ArtifactError::SessionOpen)
    ));
    let p = prepare_shadow_baseline(a, s.clone(), 6, ANALYSIS_TOTAL_BYTES).unwrap();
    assert!(Arc::ptr_eq(p.settings(), &s));
    assert!(p.manifest().admission.is_none());
    assert_eq!(
        p.shadow_estimate(&[0.; 6], 6).unwrap().terminal.center_bps,
        1.
    );
    assert_eq!(port.try_session_state(), Some(SessionState::Open));
}
#[test]
fn shadow_preparation_reuses_numeric_causal_content_and_budget_guards() {
    let s = settings();
    let a = artifact(&s, BaselineModel::C1, 1.);
    assert!(prepare_shadow_baseline(a.clone(), s.clone(), 3, ANALYSIS_TOTAL_BYTES).is_err());
    assert!(prepare_shadow_baseline(a.clone(), s.clone(), 6, 1).is_err());
    let mut bad = a.clone();
    bad.coefficients[0] = f64::NAN;
    assert!(prepare_shadow_baseline(bad, s.clone(), 6, ANALYSIS_TOTAL_BYTES).is_err());
    let mut bad = a;
    bad.intercept_bps = 2.;
    assert!(prepare_shadow_baseline(bad, s, 6, ANALYSIS_TOTAL_BYTES).is_err());
}
#[test]
fn a_shadow_estimator_cannot_produce_an_admitted_production_forecast() {
    let w = adaptive_model_proof::World::new();
    let s = w.native.settings.clone();
    let m = model(&s, BaselineModel::B0, 0.);
    let input = w.current().input.clone();
    let c = w.context(0);
    let selected = admit_analysis_inputs(input, &c).unwrap();
    let vector = Arc::new(
        select_baseline_features(selected, &FeatureSchema::for_model(BaselineModel::B0), &c)
            .unwrap(),
    );
    let estimate = m.estimate(&vector, c.as_of_us).unwrap();
    assert_eq!(estimate.reason, InputReason::NotAdmitted);
    assert!(estimate.estimate.is_none());
    let pin: Arc<dyn PinnedModel> = m;
    assert!(Arc::ptr_eq(pin.settings(), &s));
    assert!(pin.requested_bytes().unwrap() < ANALYSIS_TOTAL_BYTES);
}
