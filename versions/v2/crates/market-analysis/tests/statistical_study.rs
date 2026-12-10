mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn protocol_freezes_counts_chronology_settings_and_resource_limits() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    assert!(Arc::ptr_eq(p.settings(), &f.1.settings));
    assert_eq!(p.timeline().fit.end_us, p.timeline().calibration.start_us);
    assert_eq!(p.timeline().calibration.end_us, p.test_blocks()[0].start_us);
    assert_eq!(p.test_blocks()[2].end_us, p.timeline().test.end_us);
    assert_eq!(
        p.test_blocks()[0].end_us - p.test_blocks()[0].start_us,
        166 * p.origin_stride_us()
    );
    assert!(FrozenStudyProtocol::v1(f.1.settings.clone(), u64::MAX, 16 * 1024 * 1024).is_err());
    assert!(StatisticalStudy::new(FrozenStudyProtocol::v1(f.1.settings, NOW, 1).unwrap()).is_err());
}
#[test]
fn empty_cohort_finishes_inconclusive_without_scores_confidence_or_models() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let s = StatisticalStudy::new(p.clone()).unwrap();
    let r = s.finish(p.timeline().test.end_us).unwrap();
    assert_eq!(r.disposition, ResearchDisposition::Inconclusive);
    assert_eq!(r.counts.recorded, 0);
    assert_eq!(r.counts.matched_test, 0);
    assert!(r.metrics.iter().all(Option::is_none));
    assert!(r.paired_improvement_ci.is_none());
    assert!(r.models().is_empty());
    assert!(Arc::ptr_eq(r.settings(), &f.1.settings));
}
#[test]
fn frozen_comparison_and_ablations_share_exactly_the_same_heldout_origins() {
    let r = study(true, 500);
    assert_eq!(r.counts.used_fit, 128);
    assert_eq!(r.counts.used_calibration, 128);
    assert_eq!(r.counts.per_test_block, [166, 167, 167]);
    assert_eq!(r.counts.matched_test, 500);
    assert_eq!(r.models().len(), 7);
    assert!(r.metrics.iter().all(Option::is_some));
    for m in r.metrics.iter().flatten() {
        assert_eq!(m.count, 500);
        assert_eq!(m.blocks.iter().map(|b| b.count).sum::<usize>(), 500);
    }
    assert!(r.paired_improvement_ci.unwrap().lower_bps > 0.);
    assert!(r.relative_improvement.unwrap() > 0.01);
    assert!(r.ablation_delta_to_c1[2].unwrap() > 0.);
    for m in r.models() {
        assert!(Arc::ptr_eq(m.settings(), r.settings()));
        assert!(m.artifact().manifest.admission.is_none());
    }
    assert!(matches!(
        r.disposition,
        ResearchDisposition::AcceptedForResearch | ResearchDisposition::Rejected
    ));
}
#[test]
fn insufficient_heldout_origins_never_become_empirical_admission() {
    let r = study(true, 10);
    assert_eq!(r.disposition, ResearchDisposition::Inconclusive);
    assert_eq!(r.counts.matched_test, 10);
    assert!(r.paired_improvement_ci.is_none());
}
#[test]
fn origin_features_are_never_repaired_from_later_flow() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut s = StatisticalStudy::new(p.clone()).unwrap();
    let (mut input, c) = sample(&f, NOW, 10000., 20, 0.5);
    Arc::make_mut(&mut input).evidence = None;
    let weak = Arc::downgrade(&input);
    s.capture_origin(input, &c).unwrap();
    assert!(weak.upgrade().is_none());
    let (input, c) = sample(
        &f,
        NOW + c.settings.candidate().operation_horizon_us,
        10010.,
        21,
        0.5,
    );
    s.observe(input, &c).unwrap();
    let r = s.finish(p.timeline().test.end_us).unwrap();
    assert_eq!(r.counts.missing_inputs[4], 1);
    assert_eq!(r.counts.missing_inputs[5], 1);
    assert_eq!(r.counts.b1_eligible, 1);
    assert_eq!(r.counts.c1_eligible, 0);
}
#[test]
fn equal_content_foreign_settings_are_rejected_before_origin_capture() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut s = StatisticalStudy::new(p).unwrap();
    let (input, mut c) = sample(&f, NOW, 10000., 20, 0.5);
    c.settings = Arc::new((*c.settings).clone());
    assert!(s.capture_origin(input, &c).is_err());
    assert_eq!(s.recorded(), 0);
}
