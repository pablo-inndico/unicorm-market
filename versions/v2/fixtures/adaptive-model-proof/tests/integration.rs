mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn actual_worker_retains_the_original_model_and_revokes_an_old_epoch_view() {
    let mut w = world();
    let s = w.native.settings.clone();
    let registry = Arc::new(ModelRegistry::new());
    registry.reset(s.clone()).unwrap();
    registry
        .install_reference(model(&s, BaselineModel::B0, 0.), w.native.now)
        .unwrap();
    w.worker.attach_models(registry.clone());
    w.advance(11);
    let value = w.current();
    let pinned = value.model.as_ref().unwrap();
    assert!(Arc::ptr_eq(pinned.settings(), &s));
    assert_eq!(pinned.manifest().identity.kind, BaselineModel::B0);
    assert_eq!(value.opportunity.reason(), InputReason::NotAdmitted);
    assert_eq!(
        w.cache.lock().unwrap().model_epoch,
        registry.epoch().unwrap()
    );
    let other = v2_runtime_core::SettingsPort::new()
        .apply(s.candidate().clone())
        .unwrap();
    registry.reset(other).unwrap();
    let view = w.frame().sections.assessment.unwrap();
    assert!(view.explanation.is_none());
    assert_eq!(view.status, "SUPERSEDED");
    assert_eq!(pinned.manifest().identity.kind, BaselineModel::B0);
}
#[test]
fn model_change_during_an_actual_job_cannot_commit_the_old_result() {
    let mut w = world();
    let s = w.native.settings.clone();
    let registry = Arc::new(ModelRegistry::new());
    registry.reset(s.clone()).unwrap();
    registry
        .install_reference(model(&s, BaselineModel::B0, 0.), w.native.now)
        .unwrap();
    w.worker.attach_models(registry.clone());
    w.advance(11);
    let k = w.native.now / s.operation_profile().policy.decision_cadence_us - 10000 + 1;
    let input = w.native.step(k);
    let authority = w.native.authority(&input);
    let pinned: Arc<dyn PinnedModel> = registry.lease(&s, w.native.now).unwrap().model;
    w.worker.tick_with(
        analysis_tui_proof::lane::Capture::Input(input),
        w.native.now,
        |i, c| {
            let result = compose_with_model(i, c, Some(pinned));
            let other = v2_runtime_core::SettingsPort::new()
                .apply(s.candidate().clone())
                .unwrap();
            registry.reset(other).unwrap();
            result
        },
        || 100,
        || Some(authority.clone()),
    );
    let cache = w.cache.lock().unwrap();
    assert!(cache.analysis.is_none());
    assert_eq!(cache.analysis_status, "SUPERSEDED");
    assert_eq!(cache.running_since_us, None);
}
