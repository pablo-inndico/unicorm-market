use std::sync::{Arc, Mutex};
use v2_runtime_core::SharedSettingsSnapshot;

use crate::{
    RuntimeState, market_worker::market_apply_plan_is_current,
    observation_pipeline::ObservationPipeline,
};

/// Keep the authoritative Settings guard through commit and activation. A
/// stale copy may not activate a pending plan after a newer runtime revision.
/// A committed Pending plan is maintenance, not permission to skip canonical
/// polling; only an actual rejected acquisition asks for a later turn.
pub(crate) fn apply_observation_plan_if_current(
    state: &Arc<Mutex<RuntimeState>>,
    observation: &ObservationPipeline,
    settings: &SharedSettingsSnapshot,
) -> bool {
    let Ok(runtime) = state.try_lock() else {
        return false;
    };
    observation.observe_capture(runtime.market_enabled);
    let committed = market_apply_plan_is_current(&runtime, Some(settings))
        && observation.apply_settings(settings.clone());
    drop(runtime);
    if committed {
        let _ = observation.maintain_positioning(settings.clone());
    }
    committed
}

/// Stopping public-market polling must not strand Settings/ACK maintenance at
/// an old revision. This never starts or polls the canonical adapters.
pub(crate) fn maintain_while_market_disabled(
    state: &Arc<Mutex<RuntimeState>>,
    observation: &ObservationPipeline,
) {
    let settings = state
        .try_lock()
        .ok()
        .and_then(|runtime| runtime.runtime.applied_settings_snapshot().cloned());
    if let Some(settings) = settings {
        let _ = apply_observation_plan_if_current(state, observation, &settings);
    }
}
