mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn periodic_background_training_pins_one_candidate_and_coalesces_later_ticks() {
    let s = settings();
    let registry = Arc::new(ModelRegistry::new());
    let start = 4_000_000_000;
    let cadence = s.operation_profile().policy.decision_cadence_us;
    let mut learner = AdaptiveLearner::new(s.clone(), registry.clone(), start).unwrap();
    let mut first = None;
    for k in 0..900 {
        let at = start + k * cadence;
        let (input, c) = frame(&s, at, k + 20, 10000., 1);
        learner.step(input, &c, || at + 100).unwrap();
        if first.is_none() {
            first = learner.status().candidate_id;
        }
    }
    let status = learner.status();
    assert!(first.is_some());
    assert_eq!(status.candidate_id, first);
    assert_eq!(status.state, LearningState::Evaluating);
    assert!(status.coalesced >= 1);
    assert!(status.paired < 10);
    assert!(Arc::ptr_eq(&status.settings, &s));
    assert!(status.requested_bytes < ADAPTIVE_TOTAL_BYTES);
    let active = registry.lease(&s, status.assessed_at_us).unwrap();
    assert_eq!(active.model.manifest().identity.kind, BaselineModel::B0);
    assert!(active.model.manifest().admission.is_none());
}
#[test]
fn a_clock_jump_does_not_train_on_unobserved_future_outcomes() {
    let s = settings();
    let registry = Arc::new(ModelRegistry::new());
    let start = 4_000_000_000;
    let mut learner = AdaptiveLearner::new(s.clone(), registry.clone(), start).unwrap();
    let (input, c) = frame(&s, start, 20, 10000., 1);
    learner.step(input, &c, || start + 100).unwrap();
    learner
        .invalidate(start + 10_000_000_000, InputReason::MissingInput)
        .unwrap();
    assert!(registry.lease(&s, start + 10_000_000_000).is_none());
    assert!(learner.status().candidate_id.is_none());
    assert_eq!(learner.status().mature, 0);
}
