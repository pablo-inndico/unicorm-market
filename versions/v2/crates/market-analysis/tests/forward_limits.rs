#![allow(
    clippy::duplicate_mod,
    reason = "Reuse accepted private fixtures read-only without changing their visibility"
)]
#[path = "estimator_common/mod.rs"]
mod estimator_common;
mod forward_common;
use forward_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

fn prepared(f: &Fixture, mode: usize) -> Arc<PreparedBaseline> {
    let (mut artifact, _, vector) = estimator_common::fixture(BaselineModel::B0);
    let h = f.1.settings.candidate().operation_horizon_us;
    artifact.fit_started_us = NOW;
    artifact.manifest.fit_through_us = NOW + h;
    artifact.calibration_started_us = NOW + 3 * h;
    artifact.manifest.calibration_through_us = NOW + 4 * h;
    artifact.valid_from_us = NOW + 4 * h + 1;
    artifact.valid_until_us = NOW + 20 * h;
    match mode {
        1 => artifact.manifest.fit_through_us = NOW + 3 * h,
        2 => artifact.calibration_started_us = NOW + 3 * h - 1,
        3 => artifact.manifest.calibration_through_us = NOW + 6 * h,
        _ => {}
    }
    artifact.valid_from_us = artifact.manifest.calibration_through_us + 1;
    if mode == 1 {
        artifact.calibration_started_us += 1;
    }
    let settings = if mode == 4 {
        Arc::new((*f.1.settings).clone())
    } else {
        f.1.settings.clone()
    };
    let (artifact, mut request, _) = estimator_common::request(artifact, settings, vector);
    request.as_of_us = NOW + 6 * h + 2;
    request.admission = None;
    prepare_baseline(artifact, &request).unwrap()
}
fn quantiles() -> TerminalEstimate {
    TerminalEstimate {
        center_bps: 0.,
        q10_bps: -10.,
        q50_bps: 0.,
        q90_bps: 10.,
    }
}
#[test]
fn model_ranges_settings_and_calibration_boundary_are_qualified_before_test() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    for mode in 1..5 {
        let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
        assert!(
            e.pin_model(prepared(&f, mode), NOW + 6 * h + 2).is_err(),
            "mode{mode}"
        );
        assert!(e.model().is_none());
    }
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    assert!(e.pin_model(prepared(&f, 0), NOW + 6 * h - 1).is_err());
    e.pin_model(prepared(&f, 0), NOW + 6 * h + 2).unwrap();
    assert!(Arc::ptr_eq(e.model().unwrap().settings(), e.settings()));
    assert!(e.model().unwrap().manifest().admission.is_none());
    assert_eq!(
        e.pin_model(prepared(&f, 0), NOW + 6 * h + 2),
        Err(EvaluationError::ModelAlreadyPinned)
    );
}
#[test]
fn predictions_cannot_be_backfilled_after_outcomes_and_remain_frozen() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    assert_eq!(
        e.register_origin(Some(quantiles())),
        Err(EvaluationError::WrongPhase)
    );
    e.pin_model(prepared(&f, 0), NOW + 6 * h + 2).unwrap();
    let at = NOW + 6 * h + 2;
    observe(&mut e, sample(&f, at, 10000., 21));
    let id = e.register_origin(Some(quantiles())).unwrap();
    assert_eq!(
        e.register_origin(Some(quantiles())),
        Err(EvaluationError::DuplicateOrigin)
    );
    observe(&mut e, sample(&f, at + h, 10020., 22));
    let y = e.label(id, EvaluationPhase::Test).unwrap();
    close(y.return_bps, 20.);
    close(y.scores.unwrap().interval_score_bps, 120.);
    assert_eq!(e.rows()[id].forecast, Some(quantiles()));
    assert_eq!(
        e.pin_model(prepared(&f, 0), at + h),
        Err(EvaluationError::ModelAlreadyPinned)
    );
}
#[test]
fn scoring_overflow_does_not_remove_a_valid_market_outcome() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    let at = NOW + 6 * h + 2;
    e.pin_model(prepared(&f, 0), at).unwrap();
    observe(&mut e, sample(&f, at, 10000., 20));
    let q = TerminalEstimate {
        center_bps: 0.,
        q10_bps: -f64::MAX,
        q50_bps: 0.,
        q90_bps: f64::MAX,
    };
    let id = e.register_origin(Some(q)).unwrap();
    observe(&mut e, sample(&f, at + h, 10010., 21));
    let y = e.label(id, EvaluationPhase::Test).unwrap();
    close(y.return_bps, 10.);
    assert_eq!(y.scores, None);
    assert_eq!(y.score_reason, Some(InputReason::NonFinite));
}
#[test]
fn endpoint_age_is_measured_at_deadline_and_later_gap_cannot_censor_it() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let cadence = f.1.settings.operation_profile().policy.decision_cadence_us;
    for excess in 0..=1 {
        let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
        observe(&mut e, sample(&f, NOW, 10000., 20));
        let id = e.register_origin(None).unwrap();
        observe(&mut e, sample(&f, NOW + h - cadence - excess, 10010., 21));
        e.advance(NOW + h + 5 * cadence).unwrap();
        if excess == 0 {
            assert_eq!(
                e.label(id, EvaluationPhase::Fit).unwrap().endpoint_age_us,
                cadence
            );
        } else {
            assert_eq!(
                e.rows()[id].state,
                EvaluationLabelState::Excluded(EvaluationExclusion::StaleEndpoint)
            );
        }
        let frozen = e.rows()[id].clone();
        let mut bad = sample(&f, NOW + h + 6 * cadence, 10020., 22);
        bad.1.sources[0].valid = false;
        assert!(e.observe(bad.0, &bad.1).is_err());
        assert_eq!(e.rows()[id], frozen);
    }
}
#[test]
fn one_finite_cohort_proves_fixed_capacity_and_releases_native_leases() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let before = (
        Arc::strong_count(&f.0),
        Arc::strong_count(f.0.context.as_ref().unwrap().source.as_ref().unwrap()),
    );
    let mut p = plan(&f, 4096);
    p.fit.end_us = NOW + 300 * h;
    p.calibration.start_us = NOW + 301 * h;
    p.calibration.end_us = NOW + 305 * h;
    p.test.start_us = NOW + 306 * h;
    p.test.end_us = NOW + 310 * h;
    let mut e = ForwardEvaluator::new(p).unwrap();
    let bytes = e.requested_bytes().unwrap();
    let mut times = [0u128; 128];
    for (i, time) in times.iter_mut().enumerate() {
        let at = NOW + i as u64 * 2 * h;
        let origin = sample(&f, at, 10000., 20 + i as u64 * 2);
        let endpoint = sample(&f, at + h, 10010., 21 + i as u64 * 2);
        let native = Arc::downgrade(&origin.0);
        let timer = std::time::Instant::now();
        observe(&mut e, origin);
        let id = e.register_origin(None).unwrap();
        observe(&mut e, endpoint);
        assert!(e.label(id, EvaluationPhase::Fit).is_ok());
        *time = timer.elapsed().as_micros();
        assert!(native.upgrade().is_none());
        assert_eq!(e.requested_bytes().unwrap(), bytes);
    }
    times.sort();
    println!(
        "FORWARD_COHORT turns=128 p50_us={} p95_us={} p99_us={} max_us={} requested_bytes={}",
        times[63], times[121], times[126], times[127], bytes
    );
    assert_eq!(e.rows().len(), 128);
    assert!(bytes < 16 * 1024 * 1024);
    assert_eq!(
        before,
        (
            Arc::strong_count(&f.0),
            Arc::strong_count(f.0.context.as_ref().unwrap().source.as_ref().unwrap())
        )
    );
}
