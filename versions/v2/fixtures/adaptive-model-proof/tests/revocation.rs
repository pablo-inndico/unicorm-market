mod common;
use adaptive_model_proof::learning_driver::ModelLearningDriver;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn known_cache_revocation_censors_pending_labels_but_busy_guards_do_not() {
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
    let mut driver = ModelLearningDriver::new(r.clone());
    driver
        .poll_with(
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
    assert_eq!(r.status(&s).unwrap().pending, 1);
    let guard = w.cache.lock().unwrap();
    assert_eq!(
        driver.poll(&w.cache, &w.authority, &w.native.reader, || w
            .authority
            .assessed_at_us
            + 1),
        Err(InputReason::Capacity)
    );
    drop(guard);
    assert_eq!(r.status(&s).unwrap().pending, 1);
    {
        let mut c = w.cache.lock().unwrap();
        c.analysis = None;
        c.analysis_reason = InputReason::MissingInput;
    }
    assert_eq!(
        driver.poll(&w.cache, &w.authority, &w.native.reader, || w
            .authority
            .assessed_at_us
            + 2),
        Err(InputReason::MissingInput)
    );
    let status = r.status(&s).unwrap();
    assert_eq!(status.pending, 0);
    assert_eq!(status.excluded, 1);
    assert_eq!(status.mature, 0);
}
#[test]
fn disabling_learning_keeps_the_ownership_credit_until_inner_leases_are_released() {
    let on = settings();
    let mut c = on.candidate().clone();
    c.adaptive_model.enabled = false;
    let off = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
    let r = ModelRegistry::new();
    assert_eq!(r.reserve_for(&off), 0);
    r.reset(on.clone()).unwrap();
    r.install_reference(model(&on, BaselineModel::B0, 0.), 6)
        .unwrap();
    let m = r.lease(&on, 7).unwrap();
    let held = m.model.artifact().clone();
    drop(m);
    assert_eq!(r.reserve_for(&off), MODEL_RESERVE_BYTES);
    r.reset(off.clone()).unwrap();
    assert_eq!(r.reserve_for(&off), MODEL_RESERVE_BYTES);
    drop(held);
    assert_eq!(r.reserve_for(&off), 0);
}
