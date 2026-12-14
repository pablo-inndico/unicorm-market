mod common;
use adaptive_model_proof::learning_driver::ModelLearningDriver;
use common::*;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn blocked_learning_work_holds_no_online_cache_guard_or_producer_wait() {
    let mut w = world();
    let registry = Arc::new(ModelRegistry::new());
    registry.reset(w.native.settings.clone()).unwrap();
    w.worker.attach_models(registry.clone());
    w.advance(0);
    let cache = w.cache.clone();
    let authority = w.authority.clone();
    let reader = w.native.reader.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let learner = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut d = ModelLearningDriver::new(registry);
            d.poll_with(
                &cache,
                &authority,
                &reader,
                || authority.assessed_at_us,
                |l, i, c| {
                    ready_tx.send(()).unwrap();
                    release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                    l.step(i, c, || c.as_of_us + 100)
                },
            )
        })
        .unwrap();
    ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    for _ in 0..16 {
        w.advance(11);
        assert!(w.current().assessed_at_us >= w.authority.assessed_at_us - 11);
    }
    release_tx.send(()).unwrap();
    assert!(learner.join().unwrap().is_ok());
}
#[test]
fn driver_shares_actual_settings_and_never_trains_on_unqualified_native_depth() {
    let mut w = world();
    let registry = Arc::new(ModelRegistry::new());
    registry.reset(w.native.settings.clone()).unwrap();
    w.worker.attach_models(registry.clone());
    w.advance(0);
    let mut driver = ModelLearningDriver::new(registry.clone());
    driver
        .poll(&w.cache, &w.authority, &w.native.reader, || {
            w.authority.assessed_at_us + 100
        })
        .unwrap();
    let status = registry.status(&w.native.settings).unwrap();
    assert!(Arc::ptr_eq(&status.settings, &w.native.settings));
    assert_eq!(status.mature, 0);
    assert!(status.active_id.is_none());
    assert_eq!(status.state, LearningState::Warming);
}
