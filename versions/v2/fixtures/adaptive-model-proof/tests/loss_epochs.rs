mod common;
use adaptive_model_proof::learning_driver::ModelLearningDriver;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn normal_publication_progress_preserves_pending_but_a_known_loss_epoch_censors_it() {
    let mut h = analysis_tui_proof::fixture::Harness::new();
    let mut candidate = h.settings.candidate().clone();
    candidate.adaptive_model.enabled = true;
    candidate.operation_horizon_us = 600_000_000;
    h.settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    h.stage = v2_runtime_core::MarketEvidenceStage::from_settings(Some(h.settings.clone()));
    h.context = v2_runtime_core::ContextAggregator::from_settings(Some(h.settings.clone()));
    let input = h.warm();
    let mut w = adaptive_model_proof::World::from_seed(h, input);
    let s = w.native.settings.clone();
    let r = Arc::new(ModelRegistry::new());
    r.reset(s.clone()).unwrap();
    w.worker.attach_models(r.clone());
    w.advance(0);
    let mut d = ModelLearningDriver::new(r.clone());
    d.poll_with(
        &w.cache,
        &w.authority,
        &w.native.reader,
        || w.authority.assessed_at_us,
        |l, _, c| {
            let (i, c) = frame(&s, c.as_of_us, 20, 10000., 1);
            l.step(i, &c, || c.as_of_us + 1)
        },
    )
    .unwrap();
    let k = w.native.now / s.operation_profile().policy.decision_cadence_us - 10000 + 1;
    let input = w.native.step(k);
    w.authority = w.native.authority(&input);
    assert!(
        d.poll(&w.cache, &w.authority, &w.native.reader, || w
            .authority
            .assessed_at_us)
            .is_err()
    );
    assert_eq!(
        r.status(&s).unwrap().pending,
        1,
        "ordinary publication progress is not source loss"
    );
    drop(w.native.reader.revoke());
    w.authority.fence = w.native.reader.stable_fence();
    assert!(
        d.poll(&w.cache, &w.authority, &w.native.reader, || w
            .authority
            .assessed_at_us
            + 1)
            .is_err()
    );
    assert_eq!(r.status(&s).unwrap().pending, 0);
    assert_eq!(r.status(&s).unwrap().excluded, 1);
}
#[test]
fn late_known_revocation_censors_still_pending_intervals_before_any_finalization() {
    let s = settings();
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let start = 4_000_000_000;
    let h = s.candidate().operation_horizon_us;
    for (at, seq) in [(start, 20), (start + h - 1, 21)] {
        let (i, c) = frame(&s, at, seq, 10000., 1);
        rows.observe(i, &c).unwrap();
    }
    rows.invalidate(start + h + 1, InputReason::GenerationChanged)
        .unwrap();
    assert!(matches!(
        rows.rows()[0].temporal.state,
        EvaluationLabelState::Excluded(_)
    ));
}
