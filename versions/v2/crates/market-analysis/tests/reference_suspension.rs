//! New causal endpoint suspension proofs, not a predictive admission study.
mod study_common;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn evaluator() -> (Fixture, ForwardEvaluator) {
    let f = fixture();
    let p = ForwardEvaluationPlan {
        schema_version: FORWARD_EVALUATION_SCHEMA_VERSION,
        settings: f.1.settings.clone(),
        fit: EvaluationWindow {
            start_us: NOW,
            end_us: NOW + 2_000_000_000,
        },
        calibration: EvaluationWindow {
            start_us: NOW + 2_000_000_000,
            end_us: NOW + 2_000_000_001,
        },
        test: EvaluationWindow {
            start_us: NOW + 2_000_000_001,
            end_us: NOW + 2_000_000_002,
        },
        max_rows: 8,
        available_bytes: 16 * 1024 * 1024,
    };
    let mut e = ForwardEvaluator::new(p).unwrap();
    let x = sample(&f, NOW, 10000., 100, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.register_origin(None).unwrap();
    (f, e)
}
#[test]
fn c1_repair_endpoint_recovers_only_from_a_genuine_predeadline_observation() {
    let (f, mut e) = evaluator();
    let deadline = e.rows()[0].deadline_us;
    e.suspend_reference(NOW + 1_000_000).unwrap();
    assert_eq!(e.rows()[0].endpoint, None);
    assert_eq!(e.rows()[0].state, EvaluationLabelState::Pending);
    let x = sample(&f, deadline - 1_000_000, 10001., 101, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.advance(deadline).unwrap();
    assert!(matches!(
        e.rows()[0].state,
        EvaluationLabelState::Matured(_)
    ));
}
#[test]
fn c1_repair_endpoint_loss_at_deadline_cannot_mature_or_be_backfilled() {
    let (f, mut e) = evaluator();
    let deadline = e.rows()[0].deadline_us;
    let x = sample(&f, deadline - 1, 10001., 101, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.suspend_reference(deadline).unwrap();
    assert_eq!(
        e.rows()[0].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::MissingEndpoint)
    );
    let x = sample(&f, deadline + 1, 10002., 102, 0.);
    e.observe(x.0, &x.1).unwrap();
    assert_eq!(
        e.rows()[0].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::MissingEndpoint)
    );
}
#[test]
fn c1_repair_endpoint_suspension_does_not_hide_a_real_reference_scope_change() {
    let (f, mut e) = evaluator();
    e.suspend_reference(NOW + 1).unwrap();
    let (mut input, mut c) = sample(&f, NOW + 2, 10001., 101, 0.);
    let input = std::sync::Arc::make_mut(&mut input);
    let p = input.context.as_mut().unwrap();
    std::sync::Arc::make_mut(p.source.as_mut().unwrap())
        .current
        .generation += 1;
    c.sources[0].generation += 1;
    assert!(e.observe(std::sync::Arc::new(input.clone()), &c).is_err());
    assert!(matches!(
        e.rows()[0].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::InvalidSource(
            InputReason::GenerationChanged
        ))
    ));
}

#[test]
fn c1_repair_late_loss_handling_clears_overdue_unfinalized_endpoint() {
    let (f, mut e) = evaluator();
    let deadline = e.rows()[0].deadline_us;
    let x = sample(&f, deadline - 1, 10001., 101, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.suspend_reference(deadline + 1).unwrap();
    assert_eq!(
        e.rows()[0].state,
        EvaluationLabelState::Excluded(EvaluationExclusion::MissingEndpoint)
    );
}
#[test]
fn c1_repair_public_evaluator_rejects_a_represented_preloss_sample() {
    let (f, mut e) = evaluator();
    let deadline = e.rows()[0].deadline_us;
    let (x, mut c) = sample(&f, deadline - 1_000_000, 10001., 101, 0.);
    e.observe(x.clone(), &c).unwrap();
    e.suspend_reference(deadline - 500_000).unwrap();
    c.as_of_us = deadline - 1;
    assert!(e.observe(x, &c).is_err());
    e.advance(deadline).unwrap();
    assert!(!matches!(
        e.rows()[0].state,
        EvaluationLabelState::Matured(_)
    ));
}
#[test]
fn c1_repair_invalid_late_observation_cannot_finalize_before_validation() {
    let (f, mut e) = evaluator();
    let deadline = e.rows()[0].deadline_us;
    let x = sample(&f, deadline - 1, 10001., 101, 0.);
    e.observe(x.0, &x.1).unwrap();
    let (mut x, c) = sample(&f, deadline + 1, 10001., 102, 0.);
    std::sync::Arc::make_mut(&mut x).context = None;
    assert!(e.observe(x, &c).is_err());
    assert!(!matches!(
        e.rows()[0].state,
        EvaluationLabelState::Matured(_)
    ));
}
