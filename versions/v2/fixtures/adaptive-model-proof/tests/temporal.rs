mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn a_prediction_delayed_by_the_worker_is_not_backdated() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let mut t =
        CandidateTrial::new(r.lease(&s, 7).unwrap(), model(&s, BaselineModel::C1, 1.), 8).unwrap();
    let at = 10;
    let late = at + s.operation_profile().policy.decision_cadence_us + 1;
    assert_eq!(
        t.begin_checked([0.; 6], at, 1, || late),
        Err(InputReason::Stale)
    );
    assert!(t.pending_origin().is_none());
    t.begin_checked([0.; 6], late + 1, 1, || late + 2).unwrap();
}
#[test]
fn a_retired_inner_artifact_blocks_new_generation_training_until_released() {
    let s = settings();
    let r = Arc::new(ModelRegistry::new());
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let m = r.lease(&s, 7).unwrap();
    let inner = m.model.artifact().clone();
    drop(m);
    let other = v2_runtime_core::SettingsPort::new()
        .apply(s.candidate().clone())
        .unwrap();
    r.reset(other).unwrap();
    assert!(!r.training_available());
    drop(inner);
    assert!(r.training_available());
}
