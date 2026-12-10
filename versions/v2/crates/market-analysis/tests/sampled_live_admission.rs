//! NEW sampled-population branch proof. Synthetic responses are algorithm-only.
mod sampled_live_common;
use sampled_live_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn sampled_stat_new_population_requires_its_private_accepted_procedure_for_current_inference() {
    let f = live_fixture();
    let settings = f.1.settings.clone();
    let p =
        FrozenStudyProtocol::sampled_live_clock(settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut study = LiveProcedureStudy::new(p.clone()).unwrap();
    let mut seq = 100;
    let calibration_end = p.timeline().calibration.end_us;
    let mut at = NOW;
    while at < calibration_end {
        seq += 1;
        let y = 10000. * (price(at + 600_000_000) / price(at) - 1.);
        let x = sampled(&f, at, price(at), seq, y / 200.);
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
            let x = sampled(&f, at, price(at), seq, (y - noise) / 200.);
            study.observe(x.0, &x.1, Some(&active), || at).unwrap();
            assert_eq!(
                Arc::strong_count(&active),
                1,
                "no historical model lease may survive capture"
            );
            seq += 1;
            let end = at + 600_000_000;
            let x = sampled(&f, end, price(end), seq, 0.);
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

    let at = end + 5;
    let x = sampled(&f, at, price(at), seq + 1, 0.);
    let admitted = admit_analysis_inputs(x.0.clone(), &x.1).unwrap();
    let v = Arc::new(select_baseline_features(admitted, &FeatureSchema::b0(), &x.1).unwrap());
    let result = qualified.model.estimate(&v, at).unwrap();
    assert_eq!(result.state, AnalysisState::Available);
    assert!(
        qualified
            .model
            .manifest()
            .admission
            .as_ref()
            .unwrap()
            .report_id
            .starts_with(&format!("procedure:{SAMPLED_LIVE_STUDY_VERSION}:"))
    );
    let copied = prepare_shadow_baseline(
        qualified.model.artifact().artifact().clone(),
        settings.clone(),
        at,
        ANALYSIS_TOTAL_BYTES,
    )
    .unwrap();
    assert_eq!(
        BaselineEstimator::new(copied)
            .estimate(&v, at)
            .unwrap()
            .reason,
        InputReason::NotAdmitted,
        "copying artifact bytes must lose private population authority"
    );
    let (mut legacy, mut c) = x;
    let p = Arc::make_mut(&mut legacy).context.as_mut().unwrap();
    p.sampled = None;
    Arc::make_mut(p.source.as_mut().unwrap()).current.route = "canonical-context".into();
    c.sources[0] = p.source.as_ref().unwrap().current.clone();
    let v = Arc::new(
        select_baseline_features(
            admit_analysis_inputs(legacy, &c).unwrap(),
            &FeatureSchema::b0(),
            &c,
        )
        .unwrap(),
    );
    assert_eq!(
        qualified.model.estimate(&v, at).unwrap().reason,
        InputReason::NotAdmitted,
        "sampled qualification cannot authorize a different population"
    );
}
