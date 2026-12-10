mod estimator_common;
use estimator_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn b0_b1_c1_are_substitutable_and_preserve_exact_settings_and_request() {
    for (kind, center) in [
        (BaselineModel::B0, 0.),
        (BaselineModel::B1, 5.5),
        (BaselineModel::C1, 10.7),
    ] {
        let (a, r, input) = fixture(kind);
        let prepared = prepare_baseline(a, &r).unwrap();
        let estimator = BaselineEstimator::new(prepared);
        let port: &dyn EstimatorPort = &estimator;
        let out = port.estimate(&input, NOW).unwrap();
        let e = out.estimate.unwrap();
        assert!((e.center_bps - center).abs() < 1e-12);
        assert!((e.q10_bps - center - 1.).abs() < 1e-12);
        assert!((e.q50_bps - center - 5.).abs() < 1e-12);
        assert!((e.q90_bps - center - 9.).abs() < 1e-12);
        assert!(Arc::ptr_eq(port.settings(), &r.settings));
        assert!(Arc::ptr_eq(out.inputs.as_ref().unwrap(), &input));
        assert!(
            out.validate(Some(port.manifest()), Some(&input), &r.settings, NOW)
                .is_ok()
        );
        assert!(out.expires_at_us <= NOW + r.settings.candidate().stale_after_us);
    }
}
#[test]
fn unadmitted_artifact_never_produces_a_numeric_forecast() {
    for disposition in [
        None,
        Some(StudyDisposition::Rejected),
        Some(StudyDisposition::Inconclusive),
    ] {
        let (a, mut r, input) = fixture(BaselineModel::B1);
        r.admission = disposition.map(|d| {
            let mut a = r.admission.clone().unwrap();
            a.disposition = d;
            a
        });
        let estimator = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
        let out = estimator.estimate(&input, NOW).unwrap();
        assert_eq!(out.reason, InputReason::NotAdmitted);
        assert!(out.estimate.is_none());
        assert!(
            out.validate(Some(estimator.manifest()), Some(&input), &r.settings, NOW)
                .is_ok()
        );
    }
}
#[test]
fn artifact_scope_chronology_calibration_and_content_pins_are_checked() {
    let (a, r, _) = fixture(BaselineModel::B1);
    let mut b = a.clone();
    b.coefficients[0] += 1.;
    assert!(matches!(
        prepare_baseline(b, &r),
        Err(ArtifactError::DigestMismatch)
    ));
    let mut r2 = r.clone();
    r2.session_state = SessionState::Open;
    assert!(matches!(
        prepare_baseline(a.clone(), &r2),
        Err(ArtifactError::SessionOpen)
    ));
    let mut r2 = r.clone();
    r2.as_of_us = a.valid_until_us + 1;
    assert!(matches!(
        prepare_baseline(a.clone(), &r2),
        Err(ArtifactError::Contract(InputReason::Stale))
    ));
    let mut b = a.clone();
    b.ordered_residuals_bps.swap(0, 1);
    assert!(prepare_baseline(b, &r).is_err());
    let mut b = a;
    b.calibration_started_us = b.manifest.fit_through_us;
    assert!(prepare_baseline(b, &r).is_err());
}
#[test]
fn inference_rejects_foreign_settings_schema_stale_input_and_nonfinite_math() {
    let (a, r, input) = fixture(BaselineModel::B1);
    let e = BaselineEstimator::new(prepare_baseline(a.clone(), &r).unwrap());
    let mut wrong = (*input).clone();
    let mut selected = (*wrong.selection).clone();
    let mut original = (*selected.input).clone();
    original.settings = Arc::new((*r.settings).clone());
    selected.input = Arc::new(original);
    wrong.selection = Arc::new(selected);
    assert_eq!(
        e.estimate(&Arc::new(wrong), NOW).unwrap_err(),
        InputReason::ForeignSettings
    );
    assert_eq!(
        e.estimate(&input, NOW + r.settings.candidate().stale_after_us + 1)
            .unwrap_err(),
        InputReason::Stale
    );
    let mut b = a;
    b.coefficients[0] = f64::MAX;
    let (b, r2, input) = request(b, r.settings.clone(), input);
    let e = BaselineEstimator::new(prepare_baseline(b, &r2).unwrap());
    assert_eq!(e.estimate(&input, NOW).unwrap_err(), InputReason::NonFinite);
}
#[test]
fn correctly_pinned_but_invalid_artifacts_are_rejected_by_semantics() {
    for (mode, want) in [
        (0, InputReason::Warming),
        (1, InputReason::InvalidRange),
        (2, InputReason::WrongModel),
        (3, InputReason::Warming),
        (4, InputReason::FutureInput),
        (5, InputReason::WrongUnit),
    ] {
        let (mut a, r, _) = fixture(BaselineModel::B1);
        match mode {
            0 => a.ordered_residuals_bps.clear(),
            1 => a.ordered_residuals_bps.swap(0, 1),
            2 => {
                a.coefficients.pop();
            }
            3 => a.minimum_calibration_samples = 11,
            4 => a.calibration_started_us = a.manifest.fit_through_us,
            _ => a.target_unit = MeasurementUnit::Ratio,
        }
        a.calibrated_fit = baseline_fit_digest(&a).unwrap();
        let (digest, expected) = baseline_artifact_identity(&a).unwrap();
        let mut request = r;
        request.content_digest = digest;
        request.expected = expected.clone();
        request.admission.as_mut().unwrap().model = expected;
        assert!(
            matches!(prepare_baseline(a,&request),Err(ArtifactError::Contract(r)) if r==want),
            "case {mode}"
        );
    }
    let (mut a, r, input) = fixture(BaselineModel::B0);
    a.intercept_bps = 1.;
    let (a, r, input) = request(a, r.settings, input);
    assert!(matches!(
        prepare_baseline(a, &r),
        Err(ArtifactError::Contract(InputReason::WrongModel))
    ));
    drop(input);
}
#[test]
fn ceil_ranks_fit_link_and_expiry_remain_exact() {
    let (mut a, r, input) = fixture(BaselineModel::B0);
    a.ordered_residuals_bps.push(11.);
    let (a, r, input) = request(a, r.settings, input);
    let estimator = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
    let e = estimator.estimate(&input, NOW).unwrap().estimate.unwrap();
    assert_eq!([e.q10_bps, e.q50_bps, e.q90_bps], [2., 6., 10.]);
    let (mut a, mut r, _) = fixture(BaselineModel::B1);
    a.calibrated_fit = ArtifactDigest([17; 32]);
    let (digest, expected) = baseline_artifact_identity(&a).unwrap();
    r.content_digest = digest;
    r.expected = expected.clone();
    r.admission.as_mut().unwrap().model = expected;
    assert!(matches!(
        prepare_baseline(a, &r),
        Err(ArtifactError::Contract(InputReason::WrongModel))
    ));
    let (mut a, r, input) = fixture(BaselineModel::B1);
    a.valid_until_us = NOW + 1;
    let (a, r, input) = request(a, r.settings, input);
    let estimator = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
    assert_eq!(
        estimator.estimate(&input, NOW + 2).unwrap_err(),
        InputReason::Stale
    );
}
#[test]
fn declared_scope_versions_budget_and_vector_identity_cannot_be_substituted() {
    let (a, r, input) = fixture(BaselineModel::B1);
    let mut changed = r.clone();
    changed.expected.horizon_us = 1;
    assert!(matches!(
        prepare_baseline(a.clone(), &changed),
        Err(ArtifactError::Contract(InputReason::WrongHorizon))
    ));
    let mut changed = r.clone();
    changed.expected.features.fields[0].unit = MeasurementUnit::Ratio;
    assert!(matches!(
        prepare_baseline(a.clone(), &changed),
        Err(ArtifactError::Contract(InputReason::WrongUnit))
    ));
    let mut changed = r.clone();
    changed.expected.instrument = "ETHUSDT".into();
    assert!(matches!(
        prepare_baseline(a.clone(), &changed),
        Err(ArtifactError::Contract(InputReason::WrongSource))
    ));
    let mut changed = r.clone();
    changed.available_bytes = 1;
    assert!(matches!(
        prepare_baseline(a.clone(), &changed),
        Err(ArtifactError::Contract(InputReason::Capacity))
    ));
    let mut changed = a.clone();
    changed.schema_version = 2;
    assert!(matches!(
        prepare_baseline(changed, &r),
        Err(ArtifactError::Contract(InputReason::UnsupportedSchema))
    ));
    let mut changed = a.clone();
    changed.ordered_residuals_bps[0] = f64::NAN;
    assert!(matches!(
        prepare_baseline(changed, &r),
        Err(ArtifactError::Contract(InputReason::NonFinite))
    ));
    let e = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
    let mut wrong = (*input).clone();
    wrong.schema = FeatureSchema::c1();
    assert_eq!(
        e.estimate(&Arc::new(wrong), NOW).unwrap_err(),
        InputReason::WrongDefinition
    );
    let mut wrong = (*input).clone();
    wrong.as_of_us = NOW + 1;
    assert_eq!(
        e.estimate(&Arc::new(wrong), NOW).unwrap_err(),
        InputReason::FutureInput
    );
}
#[test]
fn a_later_fit_or_calibration_cannot_be_applied_retroactively_to_an_earlier_origin() {
    let (mut a, r, input) = fixture(BaselineModel::B1);
    a.manifest.calibration_through_us = NOW + 1;
    a.valid_from_us = NOW + 2;
    let (a, mut r, input) = request(a, r.settings, input);
    r.as_of_us = NOW + 3;
    r.admission.as_mut().unwrap().evaluated_through_us = NOW + 2;
    let estimator = BaselineEstimator::new(prepare_baseline(a, &r).unwrap());
    assert_eq!(
        estimator.estimate(&input, NOW + 3).unwrap_err(),
        InputReason::FutureInput
    );
}
#[test]
fn distinct_estimators_swap_on_one_unchanged_input_publication() {
    let (_, r, base) = fixture(BaselineModel::C1);
    let publication = base.selection.input.clone();
    let before = publication.context.as_ref().unwrap().snapshot.clone();
    let sources = vec![
        publication
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .current
            .clone(),
        publication
            .evidence
            .as_ref()
            .unwrap()
            .executed
            .as_ref()
            .unwrap()
            .current
            .current
            .clone(),
        publication
            .evidence
            .as_ref()
            .unwrap()
            .liquidity
            .as_ref()
            .unwrap()
            .current
            .current
            .clone(),
    ];
    let current = AnalysisReadContext {
        settings: r.settings.clone(),
        as_of_us: NOW,
        sources,
        available_bytes: r.available_bytes,
    };
    for (kind, expected) in [
        (BaselineModel::B0, 0.),
        (BaselineModel::B1, 5.5),
        (BaselineModel::C1, 10.7),
    ] {
        let (draft, _, _) = fixture(kind);
        let vector = Arc::new(
            select_baseline_features(
                base.selection.clone(),
                &FeatureSchema::for_model(kind),
                &current,
            )
            .unwrap(),
        );
        let (a, request, vector) = request(draft, current.settings.clone(), vector);
        let estimator: Box<dyn EstimatorPort> = Box::new(BaselineEstimator::new(
            prepare_baseline(a, &request).unwrap(),
        ));
        let out = estimator.estimate(&vector, NOW).unwrap();
        assert!((out.estimate.unwrap().center_bps - expected).abs() < 1e-12);
        assert!(Arc::ptr_eq(&out.settings, &current.settings));
        assert!(Arc::ptr_eq(
            &out.inputs.as_ref().unwrap().selection.input,
            &publication
        ));
    }
    assert!(Arc::ptr_eq(
        &before,
        &publication.context.as_ref().unwrap().snapshot
    ));
}
