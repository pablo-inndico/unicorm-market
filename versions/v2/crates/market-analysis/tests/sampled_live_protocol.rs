//! NEW corrected-population proofs; artificial outcomes are never market evidence.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
#[test]
fn sampled_stat_protocol_has_distinct_authority_with_unchanged_counts_clocks_and_settings() {
    let s = settings();
    let at = 4_000_000_123;
    let p = FrozenStudyProtocol::sampled_live_clock(s.clone(), at, 16 * 1024 * 1024).unwrap();
    assert_eq!(
        p.policy_version(),
        SAMPLED_LIVE_STUDY_VERSION,
        "corrected population cannot inherit the legacy protocol identity"
    );
    assert!(Arc::ptr_eq(p.settings(), &s));
    assert_eq!(p.timeline().fit.start_us, at);
    assert_eq!(p.timeline().test.end_us - at, 112 * 3_600_000_000);
    assert_eq!(STUDY_FIT_ROWS, 128);
    assert_eq!(STUDY_CALIBRATION_ROWS, 128);
    assert_eq!(STUDY_TEST_ROWS, [166, 167, 167]);
    assert_eq!(STUDY_BOOTSTRAP_REPLICATES, 1000);
    assert_eq!(STUDY_BLOCK_LENGTH, 10);
    assert_eq!(p.timeline().available_bytes, 16 * 1024 * 1024);
}

mod sampled_live_common;
use sampled_live_common::{NOW, live_fixture, sampled};
use v2_market_analysis::*;
#[test]
fn sampled_stat_population_separation_rejects_legacy_inputs_and_foreign_full_arcs() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    assert_eq!(
        study.observe(f.0.clone(), &f.1, None, || NOW),
        Err(StudyError::Input(InputReason::UnsupportedSchema))
    );
    let (mut input, c) = sampled(&f, NOW, 10000., 22, 0.);
    Arc::make_mut(&mut input).settings = settings();
    assert_eq!(
        study.observe(input, &c, None, || NOW),
        Err(StudyError::Input(InputReason::ForeignSettings))
    );
    assert!(study.qualification().is_none());
}
#[test]
fn sampled_stat_suspend_keeps_origin_and_recovers_only_with_new_predeadline_endpoint() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    let x = sampled(&f, NOW, 10000., 22, 0.);
    study.observe(x.0, &x.1, None, || NOW).unwrap();
    assert!(study.inner().records()[0].eligible[2]);
    let suspended = NOW + 1_000_000;
    study
        .suspend_reference(suspended, InputReason::InvalidBook)
        .unwrap();
    assert_eq!(
        study.inner().timeline().rows()[0].state,
        EvaluationLabelState::Pending
    );
    let endpoint = NOW + 600_000_000 - 17;
    let x = sampled(&f, endpoint, 9990., 23, 0.);
    study.observe(x.0, &x.1, None, || endpoint).unwrap();
    study.advance(NOW + 600_000_000).unwrap();
    assert!(matches!(
        study.inner().timeline().rows()[0].state,
        EvaluationLabelState::Matured(_)
    ));
    assert!(study.qualification().is_none());
}
#[test]
fn sampled_stat_overdue_suspend_cannot_mature_an_endpoint_from_before_loss() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    let x = sampled(&f, NOW, 10000., 22, 0.);
    study.observe(x.0, &x.1, None, || NOW).unwrap();
    let endpoint = NOW + 600_000_000 - 1;
    let x = sampled(&f, endpoint, 9990., 23, 0.);
    study.observe(x.0, &x.1, None, || endpoint).unwrap();
    study
        .suspend_reference(NOW + 600_000_001, InputReason::InvalidBook)
        .unwrap();
    assert!(matches!(
        study.inner().timeline().rows()[0].state,
        EvaluationLabelState::Excluded(_)
    ));
    assert!(study.qualification().is_none());
}
