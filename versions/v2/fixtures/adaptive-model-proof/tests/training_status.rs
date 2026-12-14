mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn the_background_fit_publishes_training_before_sealing_and_evaluating() {
    let s = settings();
    let r = Arc::new(ModelRegistry::new());
    let start = 4_000_000_000;
    let mut l = AdaptiveLearner::new(s.clone(), r.clone(), start).unwrap();
    let cadence = s.operation_profile().policy.decision_cadence_us;
    let mut saw = false;
    for k in 0..520 {
        let at = start + k * cadence;
        let (i, c) = frame(&s, at, k + 20, 10000., 1);
        let was_training = l.status().candidate_id.is_none();
        l.step(i, &c, || {
            if was_training {
                assert_eq!(r.status(&s).unwrap().state, LearningState::Training);
                saw = true;
            }
            at + 100
        })
        .unwrap();
    }
    assert!(saw);
    assert_eq!(l.status().state, LearningState::Evaluating);
}
