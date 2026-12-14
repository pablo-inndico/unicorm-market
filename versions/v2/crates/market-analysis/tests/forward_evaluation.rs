mod forward_common;
use forward_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn label_requires_actual_maturity_and_uses_the_original_configured_horizon() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    assert_eq!(
        e.label(id, EvaluationPhase::Fit),
        Err(EvaluationError::NotMature)
    );
    observe(&mut e, sample(&f, NOW + h - 1, 10010., 21));
    assert_eq!(
        e.label(id, EvaluationPhase::Fit),
        Err(EvaluationError::NotMature)
    );
    e.advance(NOW + h).unwrap();
    let y = e.label(id, EvaluationPhase::Fit).unwrap();
    close(y.return_bps, 10.);
    assert_eq!(y.endpoint_age_us, 1);
    assert!(y.scores.is_none());
    assert_eq!(e.rows()[id].deadline_us, NOW + h);
}
#[test]
fn observation_at_deadline_qualifies_and_later_observations_cannot_repair() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    observe(&mut e, sample(&f, NOW + h, 10020., 21));
    close(e.label(id, EvaluationPhase::Fit).unwrap().return_bps, 20.);
    let frozen = e.rows()[id].clone();
    observe(&mut e, sample(&f, NOW + h + 1, 10030., 22));
    assert_eq!(e.rows()[id], frozen);
    let mut late = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut late, sample(&f, NOW, 10000., 20));
    let id = late.register_origin(None).unwrap();
    let mut s = sample(&f, NOW + h, 10020., 21);
    s.1.as_of_us += 1;
    late.observe(s.0, &s.1).unwrap();
    assert_eq!(
        late.rows()[id].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::StaleEndpoint)
    );
}
#[test]
fn future_reference_and_source_loss_censor_pending_rows_without_zero_filling() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    for mode in 0..3 {
        let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
        observe(&mut e, sample(&f, NOW, 10000., 20));
        let id = e.register_origin(None).unwrap();
        let mut s = sample(&f, NOW + h / 2, 10010., 21);
        match mode {
            0 => s.1.as_of_us -= 1,
            1 => s.1.sources[0].valid = false,
            _ => {
                Arc::make_mut(
                    Arc::make_mut(&mut s.0)
                        .context
                        .as_mut()
                        .unwrap()
                        .source
                        .as_mut()
                        .unwrap(),
                )
                .current
                .generation += 1;
                s.1.sources[0].generation += 1;
            }
        }
        assert!(e.observe(s.0, &s.1).is_err());
        e.advance(NOW + h).unwrap();
        assert!(matches!(
            e.rows()[id].state,
            EvaluationLabelState::Excluded(_)
        ));
        assert!(e.label(id, EvaluationPhase::Fit).is_err());
    }
}
#[test]
fn overlapping_labels_are_purged_at_role_boundaries_and_within_heldout() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW + 2 * h, 10000., 20));
    let boundary = e.register_origin(None).unwrap();
    assert_eq!(
        e.rows()[boundary].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::BoundaryOverlap)
    );
    observe(&mut e, sample(&f, NOW + 6 * h, 10000., 21));
    let test = e.register_origin(None).unwrap();
    observe(&mut e, sample(&f, NOW + 6 * h + 1, 10000., 22));
    let overlap = e.register_origin(None).unwrap();
    assert_eq!(
        e.rows()[overlap].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::HeldOutOverlap)
    );
    observe(&mut e, sample(&f, NOW + 7 * h, 10010., 23));
    let touch = e.register_origin(None).unwrap();
    assert_eq!(
        e.rows()[touch].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::HeldOutOverlap)
    );
    assert_eq!(
        e.label(test, EvaluationPhase::Fit),
        Err(EvaluationError::WrongPhase)
    );
    assert!(e.label(test, EvaluationPhase::Test).is_ok());
}
#[test]
fn clock_and_duplicate_origins_cannot_rewrite_a_frozen_row() {
    let f = fixture();
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    e.register_origin(None).unwrap();
    assert_eq!(
        e.register_origin(None),
        Err(EvaluationError::DuplicateOrigin)
    );
    assert_eq!(e.advance(NOW - 1), Err(EvaluationError::ClockReversed));
    assert_eq!(e.rows().len(), 1);
}
#[test]
fn full_settings_identity_is_shared_and_equal_content_allocations_are_rejected() {
    let f = fixture();
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    assert!(Arc::ptr_eq(e.settings(), &f.1.settings));
    let mut foreign = sample(&f, NOW, 10000., 20);
    foreign.1.settings = Arc::new((*f.1.settings).clone());
    assert!(e.observe(foreign.0, &foreign.1).is_err());
    assert!(Arc::ptr_eq(e.settings(), &f.1.settings));
}
#[test]
fn capacity_stops_registration_but_does_not_stop_maturation_or_evict_rows() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 1)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    observe(&mut e, sample(&f, NOW + 1, 10000., 21));
    assert_eq!(
        e.register_origin(None),
        Err(EvaluationError::Contract(InputReason::Capacity))
    );
    observe(&mut e, sample(&f, NOW + h, 10010., 22));
    assert_eq!(e.rows().len(), 1);
    close(e.label(id, EvaluationPhase::Fit).unwrap().return_bps, 10.);
}
#[test]
fn invalid_plans_and_memory_limits_fail_before_collecting() {
    let f = fixture();
    for mode in 0..5 {
        let mut p = plan(&f, 8);
        match mode {
            0 => p.max_rows = 4097,
            1 => p.max_rows = 0,
            2 => p.available_bytes = 1,
            3 => p.calibration.start_us = p.fit.end_us - 1,
            _ => p.schema_version = 2,
        }
        assert!(ForwardEvaluator::new(p).is_err());
    }
}
#[test]
fn quantile_scores_use_declared_units_and_do_not_imply_admission() {
    let q = TerminalEstimate {
        center_bps: 0.,
        q10_bps: -10.,
        q50_bps: 0.,
        q90_bps: 10.,
    };
    let s = score_terminal_return(20., q).unwrap();
    close(s.pinball_bps[0], 3.);
    close(s.pinball_bps[1], 10.);
    close(s.pinball_bps[2], 9.);
    close(s.mean_pinball_bps, 22. / 3.);
    close(s.width_bps, 20.);
    close(s.interval_score_bps, 120.);
    assert!(!s.covered);
    assert!(score_terminal_return(0., q).unwrap().covered);
    assert!(score_terminal_return(f64::INFINITY, q).is_err());
}
