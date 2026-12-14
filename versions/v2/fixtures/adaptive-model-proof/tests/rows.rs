mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn real_observation_clock_matures_only_the_original_causal_endpoint() {
    let s = settings();
    let start = 4_000_000_000;
    let h = s.candidate().operation_horizon_us;
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let (input, c) = frame(&s, start, 20, 10000., 1);
    let weak = Arc::downgrade(&input);
    rows.observe(input, &c).unwrap();
    assert!(weak.upgrade().is_none());
    assert!(Arc::ptr_eq(rows.settings(), &s));
    let (input, c) = frame(&s, start + h, 21, 10010., 1);
    rows.observe(input, &c).unwrap();
    match rows.rows()[0].temporal.state {
        EvaluationLabelState::Matured(y) => assert!((y.return_bps - 10.).abs() < 1e-8),
        x => panic!("unexpected{x:?}"),
    }
    assert_eq!(rows.rows()[0].temporal.origin_us, start);
}
#[test]
fn a_late_endpoint_cannot_backfill_an_expired_origin() {
    let s = settings();
    let start = 4_000_000_000;
    let h = s.candidate().operation_horizon_us;
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let (input, c) = frame(&s, start, 20, 10000., 1);
    rows.observe(input, &c).unwrap();
    let (input, c) = frame(&s, start + h + 1, 21, 10010., 1);
    rows.observe(input, &c).unwrap();
    assert!(matches!(
        rows.rows()[0].temporal.state,
        EvaluationLabelState::Excluded(_)
    ));
}
#[test]
fn generation_change_and_foreign_settings_never_splice_pending_labels() {
    let s = settings();
    let start = 4_000_000_000;
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let (input, c) = frame(&s, start, 20, 10000., 1);
    rows.observe(input, &c).unwrap();
    let (input, c) = frame(&s, start + 1, 1, 10010., 2);
    rows.observe(input, &c).unwrap();
    assert!(matches!(
        rows.rows()[0].temporal.state,
        EvaluationLabelState::Excluded(_)
    ));
    let other = settings();
    let (input, c) = frame(&other, start + 2, 2, 10000., 2);
    assert!(rows.observe(input, &c).is_err());
    assert!(rows.requested_bytes().unwrap() < ADAPTIVE_TOTAL_BYTES);
}
#[test]
fn rolling_fit_and_calibration_are_purged_and_sealed_without_deep_history() {
    let s = settings();
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let start = 4_000_000_000;
    let cadence = s.operation_profile().policy.decision_cadence_us;
    for k in 0..520 {
        let (input, c) = frame(&s, start + k * cadence, k + 20, 10000. + k as f64, 1);
        rows.observe(input, &c).unwrap();
    }
    let at = start + 520 * cadence;
    let draft = rows.train(1, || at).unwrap();
    let a = draft.candidate.artifact().artifact();
    assert_eq!(a.ordered_residuals_bps.len(), 128);
    assert!(a.manifest.fit_through_us < a.calibration_started_us);
    assert!(a.manifest.calibration_through_us < a.valid_from_us);
    assert!(Arc::ptr_eq(draft.candidate.settings(), &s));
    assert!(draft.candidate.manifest().admission.is_none());
    assert!(rows.rows().len() <= 4096);
}
