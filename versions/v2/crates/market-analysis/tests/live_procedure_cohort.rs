//! Artificial-clock branch proof only. These outcomes are never real study evidence.
mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
fn live_fixture() -> Fixture {
    let mut f = fixture();
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    let input = Arc::make_mut(&mut f.0);
    input.settings = s.clone();
    let c = input.context.as_mut().unwrap();
    c.settings = s.clone();
    let n = Arc::make_mut(&mut c.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    let e = input.evidence.as_mut().unwrap();
    e.settings = s.clone();
    let n = Arc::make_mut(&mut e.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    f.1.settings = s;
    f
}
fn price(at: u64) -> f64 {
    10000. * (1. + 0.005 * ((at - NOW) as f64 / 100_000_000.).sin())
}
fn model(s: SharedSettingsSnapshot, until: u64, kind: BaselineModel) -> Arc<BaselineEstimator> {
    let mut a = BaselineArtifact {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        target_unit: MeasurementUnit::BasisPoints,
        manifest: ModelManifest {
            schema_version: 1,
            identity: ModelIdentity {
                kind,
                version: format!("adaptive-ridge-v1-1-{kind:?}"),
                features: FeatureSchema::for_model(kind),
                instrument: "BTCUSDT".into(),
                venue: s.candidate().venue,
                market_type: s.candidate().market_type,
                horizon_us: 600_000_000,
            },
            fit_through_us: 2,
            calibration_through_us: 4,
            admission: None,
        },
        fit_started_us: 1,
        calibration_started_us: 3,
        dataset_id: "synthetic-algorithm-only".into(),
        fit_run_id: "adaptive-fixed-ridge1-1".into(),
        calibration_run_id: "synthetic-cal".into(),
        valid_from_us: NOW,
        valid_until_us: until,
        intercept_bps: 0.,
        coefficients: if kind == BaselineModel::B0 {
            vec![]
        } else {
            vec![0., 0., 0., 0., 200., 0.]
        },
        ordered_residuals_bps: (0..128)
            .map(|i| {
                if i < 16 {
                    -1.
                } else if i < 112 {
                    0.
                } else {
                    1.
                }
            })
            .collect(),
        minimum_calibration_samples: 128,
        calibrated_fit: ArtifactDigest([0; 32]),
    };
    a.calibrated_fit = baseline_fit_digest(&a).unwrap();
    Arc::new(BaselineEstimator::new(
        prepare_shadow_baseline(a, s, NOW, ANALYSIS_TOTAL_BYTES).unwrap(),
    ))
}
#[test]
fn matched_delayed_procedure_report_authorizes_only_the_exact_current_registry_instance() {
    let f = live_fixture();
    let settings = f.1.settings.clone();
    let p = FrozenStudyProtocol::live_clock(settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut study = LiveProcedureStudy::new(p.clone()).unwrap();
    let mut seq = 100;
    let calibration_end = p.timeline().calibration.end_us;
    let mut at = NOW;
    while at < calibration_end {
        seq += 1;
        let y = 10000. * (price(at + 600_000_000) / price(at) - 1.);
        let x = sample(&f, at, price(at), seq, y / 200.);
        study.observe(x.0, &x.1, None, || at).unwrap();
        at += 5_000_000;
    }
    study.advance(calibration_end).unwrap();
    assert_eq!(study.state(), LiveStudyState::Evaluating);
    let active = model(
        settings.clone(),
        p.timeline().test.end_us + 3_600_000_000,
        BaselineModel::C1,
    );
    for (block, required) in STUDY_TEST_ROWS.into_iter().enumerate() {
        for i in 0..required {
            let at = p.test_blocks()[block].start_us + i as u64 * p.origin_stride_us() + 17;
            let noise = [-2., -0.8, -0.6, -0.4, -0.2, 0.2, 0.4, 0.6, 0.8, 2.][i % 10];
            let y = 10000. * (price(at + 600_000_000) / price(at) - 1.);
            seq += 1;
            let x = sample(&f, at, price(at), seq, (y - noise) / 200.);
            study.observe(x.0, &x.1, Some(&active), || at).unwrap();
            assert_eq!(
                Arc::strong_count(&active),
                1,
                "no historical model lease may survive capture"
            );
            seq += 1;
            let end = at + 600_000_000;
            let x = sample(&f, end, price(end), seq, 0.);
            study.observe(x.0, &x.1, Some(&active), || end).unwrap();
        }
    }
    let end = p.timeline().test.end_us;
    study.advance(end).unwrap();
    let report = study.report().unwrap();
    assert_eq!(report.paired, [166, 167, 167]);
    assert_eq!(
        study.state(),
        LiveStudyState::Accepted,
        "{:?} coverage {:?}, mean {:?}/{:?}",
        report.reason,
        report.adaptive.coverage,
        report.adaptive.mean_pinball_bps,
        report.fixed_b1.mean_pinball_bps
    );
    let registry = ModelRegistry::new();
    registry.reset(settings.clone()).unwrap();
    let reference = model(settings.clone(), end + 3_600_000_000, BaselineModel::B0);
    registry
        .install_reference(reference.clone(), end + 1)
        .unwrap();
    assert!(registry.qualified_lease(&settings, end + 2).is_none());
    let epoch = registry.epoch();
    registry
        .admit_procedure(study.qualification().unwrap().clone(), end + 2)
        .unwrap();
    assert_eq!(
        registry.epoch(),
        epoch,
        "admission must not reset the evaluated learner parent/trial epoch"
    );
    let qualified = registry.qualified_lease(&settings, end + 3).unwrap();
    assert_eq!(
        registry.epoch(),
        epoch,
        "materializing admission cannot alter adaptive training cadence"
    );
    assert_eq!(qualified.model.manifest().identity.kind, BaselineModel::B0);
    assert_eq!(
        qualified
            .model
            .manifest()
            .admission
            .as_ref()
            .unwrap()
            .disposition,
        StudyDisposition::ProcedureAccepted
    );
    assert!(
        reference.manifest().admission.is_none(),
        "original SHADOW authority is immutable"
    );
    assert_eq!(
        qualified.model.artifact().digest(),
        reference.artifact().digest()
    );
    assert!(Arc::ptr_eq(qualified.model.settings(), &settings));
    assert!(study.requested_bytes().unwrap() <= 16 * 1024 * 1024);
}
