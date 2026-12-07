//! New provenance cannot inherit an older population's predictive admission.
mod estimator_common;
#[path = "../../../fixtures/baseline-input.rs"]
mod inputs;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn sampled() -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    let (mut input, mut c) = inputs::fixture();
    let i = Arc::make_mut(&mut input);
    let p = i.context.as_mut().unwrap();
    Arc::make_mut(p.source.as_mut().unwrap()).current.route = SAMPLED_CONTEXT_ROUTE_V2.into();
    c.sources[0].route = SAMPLED_CONTEXT_ROUTE_V2.into();
    p.sampled = Some(Arc::new(SampledContextProof {
        settings: i.settings.clone(),
        context: p.snapshot.clone(),
        series_epoch: 1,
        fast: Default::default(),
        slow: Default::default(),
        raw_transitions: 0,
        raw_gaps: 0,
        unknown_transitions: 0,
        missing_publications: 0,
    }));
    (input, c)
}
#[test]
fn c1_repair_sampled_population_does_not_inherit_legacy_predictive_admission() {
    let (native, c) = sampled();
    let selected = admit_analysis_inputs(native, &c).unwrap();
    let v = Arc::new(select_baseline_features(selected, &FeatureSchema::b0(), &c).unwrap());
    let (a, mut r, _) = estimator_common::fixture(BaselineModel::B0);
    r.settings = c.settings.clone();
    let estimator = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
    let out = estimator.estimate(&v, c.as_of_us).unwrap();
    assert_eq!(out.state, AnalysisState::Unavailable);
    assert_eq!(out.reason, InputReason::NotAdmitted);
    assert!(out.estimate.is_none());
}
#[test]
fn c1_repair_legacy_live_protocol_cannot_relabel_the_corrected_population() {
    let (mut input, mut c) = sampled();
    let s = v2_runtime_core::SettingsPort::new()
        .restore(&v2_runtime_core::FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    Arc::make_mut(&mut input).settings = s.clone();
    c.settings = s.clone();
    let p = Arc::make_mut(&mut input).context.as_mut().unwrap();
    p.settings = s.clone();
    Arc::make_mut(p.sampled.as_mut().unwrap()).settings = s.clone();
    let p = FrozenStudyProtocol::live_clock(s, inputs::NOW, 16 * 1024 * 1024).unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    assert_eq!(
        study.observe(input, &c, None, || c.as_of_us),
        Err(StudyError::Input(InputReason::UnsupportedSchema))
    );
    assert!(study.qualification().is_none());
    assert_eq!(study.inner().recorded(), 0);
}
