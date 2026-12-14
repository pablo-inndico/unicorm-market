mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn trial(parent: ModelLease, candidate: Arc<BaselineEstimator>, start: u64) -> CandidateTrial {
    let h = parent.model.settings().candidate().operation_horizon_us;
    let stride = h + parent
        .model
        .settings()
        .operation_profile()
        .policy
        .decision_cadence_us;
    let mut t = CandidateTrial::new(parent, candidate, start - 1).unwrap();
    for i in 0..10 {
        let at = start + i * stride;
        t.begin([0.; 6], at, 1).unwrap();
        let y = if i < 8 { 1. } else { 2. };
        t.complete(at, y, at + h, at + h, 1).unwrap();
    }
    t
}
#[test]
fn a_candidate_waits_for_future_paired_outcomes_and_never_promotes_by_time() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    let b0 = model(&s, BaselineModel::B0, 0.);
    r.install_reference(b0, 6).unwrap();
    let parent = r.lease(&s, 7).unwrap();
    let c = model(&s, BaselineModel::C1, 1.);
    let mut t = CandidateTrial::new(parent, c, 7).unwrap();
    assert_eq!(t.decision(), TrialDecision::Pending);
    assert!(r.promote(&t, 1_000_000).is_err());
    t.begin([0.; 6], 8, 1).unwrap();
    let deadline = 8 + s.candidate().operation_horizon_us;
    assert!(t.complete(8, 1., deadline - 1, deadline - 1, 1).is_err());
    assert_eq!(t.paired(), 0);
    t.complete(8, 1., deadline, deadline, 1).unwrap();
    assert_eq!(t.paired(), 1);
    assert_eq!(t.decision(), TrialDecision::Pending);
}
#[test]
fn full_snapshot_swap_keeps_old_leases_immutable_and_rejects_old_parent() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let old = r.lease(&s, 7).unwrap();
    let candidate = model(&s, BaselineModel::C1, 1.);
    let t = trial(old.clone(), candidate, 10);
    assert_eq!(t.decision(), TrialDecision::Promote);
    let now = t.completed_at().unwrap();
    let new = r.promote(&t, now).unwrap();
    assert!(new.epoch > old.epoch);
    assert!(!Arc::ptr_eq(&new.model, &old.model));
    assert_eq!(
        old.model
            .artifact()
            .shadow_estimate(&[], now)
            .unwrap()
            .terminal
            .center_bps,
        0.
    );
    assert_eq!(
        new.model
            .artifact()
            .shadow_estimate(&[0.; 6], now)
            .unwrap()
            .terminal
            .center_bps,
        1.
    );
    assert!(Arc::ptr_eq(new.model.settings(), &s));
    assert!(new.model.manifest().admission.is_none());
    assert!(r.promote(&t, now).is_err());
}
#[test]
fn insufficient_or_worse_evidence_retains_the_active_model() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let old = r.lease(&s, 7).unwrap();
    let t = trial(old.clone(), model(&s, BaselineModel::C1, -5.), 10);
    assert_eq!(t.decision(), TrialDecision::Reject);
    assert!(r.promote(&t, t.completed_at().unwrap()).is_err());
    assert!(Arc::ptr_eq(
        &r.lease(&s, t.completed_at().unwrap()).unwrap().model,
        &old.model
    ));
}
#[test]
fn a_settings_revision_cannot_publish_an_old_candidate_even_with_equal_values() {
    let s = settings();
    let r = ModelRegistry::new();
    r.reset(s.clone()).unwrap();
    r.install_reference(model(&s, BaselineModel::B0, 0.), 6)
        .unwrap();
    let t = trial(
        r.lease(&s, 7).unwrap(),
        model(&s, BaselineModel::C1, 1.),
        10,
    );
    let other = v2_runtime_core::SettingsPort::new()
        .apply(s.candidate().clone())
        .unwrap();
    assert!(!Arc::ptr_eq(&other, &s));
    r.reset(other.clone()).unwrap();
    assert!(r.promote(&t, t.completed_at().unwrap()).is_err());
    assert!(r.lease(&other, t.completed_at().unwrap()).is_none());
}
