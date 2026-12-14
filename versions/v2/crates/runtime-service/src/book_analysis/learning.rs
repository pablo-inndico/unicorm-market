//! One optional learning owner; producers never await it or its model publication.
use super::cache::{CurrentAuthority, LaneCache};
use crate::{RuntimeState, analysis_provider::NativeReader};
use std::sync::{Arc, Mutex, Weak};
use v2_market_analysis::ModelRegistry;
pub(super) mod driver;
use driver::ModelLearningDriver;
pub(super) fn start(
    state: Weak<Mutex<RuntimeState>>,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    registry: Arc<ModelRegistry>,
) {
    std::thread::Builder::new()
        .name("v2-model-learning".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut driver = ModelLearningDriver::new(registry.clone());
            while let Some(root) = state.upgrade() {
                let current = root.try_lock().ok().and_then(|s| {
                    Some(CurrentAuthority {
                        settings: s.runtime.applied_settings_snapshot()?.clone(),
                        source: s.runtime.market_source_state(),
                        fence: reader.stable_fence(),
                        enabled: s.market_enabled,
                        assessed_at_us: crate::now_us(),
                    })
                });
                drop(root);
                if let Some(a) = current {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        driver.poll(&cache, &a, &reader, crate::now_us)
                    }));
                    if result.is_err() {
                        driver = ModelLearningDriver::new(registry.clone());
                        let mut v =
                            v2_analysis_contracts::ModelLifecycle::new(a.settings, crate::now_us());
                        v.state = v2_analysis_contracts::LearningState::Fault;
                        v.reason = "LEARNING_WORKER_FAULT";
                        let _ = registry.publish_status(v);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        })
        .expect("bounded model-learning worker must start");
}
