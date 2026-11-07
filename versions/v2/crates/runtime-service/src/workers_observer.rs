use std::{
    sync::{Arc, Mutex, RwLock},
    thread,
    time::Duration,
};

use v2_runtime_core::{DEFAULT_MARKET_STALE_AFTER_US, OperatorSnapshot};

#[cfg(feature = "roadmap-5e")]
use crate::observation_pipeline::{ObservationAppendixRead, ObservationPipeline};
use crate::{
    RuntimeState,
    evidence_pipeline::EvidencePipeline,
    now_us,
    operator_projection::OperatorProjection,
    operator_snapshot::{publish_operator_cache, snapshot_with_evidence},
};

const OPERATOR_PUBLISH_INTERVAL: Duration = Duration::from_millis(250);
const OPERATOR_RETRY_INTERVAL: Duration = Duration::from_millis(5);

pub(crate) fn spawn_supervision_worker(
    state: Arc<Mutex<RuntimeState>>,
    projection: OperatorProjection,
    evidence: EvidencePipeline,
) {
    thread::Builder::new()
        .name("v2-supervision".to_owned())
        .spawn(move || {
            loop {
                let mut observation = None;
                let mut context_capture = None;
                if let Ok(mut state) = state.lock() {
                    let stale_after_us = state.runtime.applied_settings_snapshot().map_or_else(
                        || DEFAULT_MARKET_STALE_AFTER_US,
                        |snapshot| snapshot.candidate().stale_after_us,
                    );
                    if state.runtime.mark_market_stale_at(now_us(), stale_after_us) {
                        observation = state.runtime.market_observation();
                    }
                    let tick_us = now_us();
                    if state.runtime.sample_context_at(tick_us) {
                        observation = state.runtime.market_observation();
                        if let (Some(sample), Some(settings)) = (
                            observation.clone(),
                            state.runtime.applied_settings_snapshot().cloned(),
                        ) {
                            context_capture = Some((sample, settings));
                        }
                    }
                    state.runtime.supervise_open_positions_at(tick_us);
                }
                if let Some(observation) = observation {
                    projection.try_publish(observation);
                }
                if let Some((sample, settings)) = context_capture {
                    evidence.try_publish_context(sample, settings);
                }
                thread::sleep(Duration::from_millis(250));
            }
        })
        .expect("supervision worker must start");
}

pub(crate) fn spawn_operator_publisher(
    state: Arc<Mutex<RuntimeState>>,
    projection: OperatorProjection,
    evidence: EvidencePipeline,
    published: Arc<RwLock<OperatorSnapshot>>,
    #[cfg(feature = "roadmap-5e")] observation: ObservationPipeline,
) {
    thread::Builder::new()
        .name("v2-operator-publication".to_owned())
        .spawn(move || {
            #[cfg(feature = "roadmap-5e")]
            let mut completion_diagnostic = None;
            loop {
                #[cfg(feature = "roadmap-5e")]
                if let Some(message) =
                    observation.take_completion_diagnostic(&mut completion_diagnostic)
                {
                    write_observation_diagnostic_to(&mut std::io::stderr(), &message);
                }
                let refreshed = try_refresh_operator_snapshot(
                    &state,
                    &projection,
                    &evidence,
                    &published,
                    #[cfg(feature = "roadmap-5e")]
                    &observation,
                );
                thread::sleep(if refreshed {
                    OPERATOR_PUBLISH_INTERVAL
                } else {
                    OPERATOR_RETRY_INTERVAL
                });
            }
        })
        .expect("operator publication worker must start");
}

/// Diagnostics are best-effort. A closed service stderr must not terminate
/// the sole operator publisher or prevent its next composite refresh.
#[cfg(feature = "roadmap-5e")]
pub(crate) fn write_observation_diagnostic_to(sink: &mut impl std::io::Write, message: &str) {
    let _ = writeln!(sink, "{message}");
}

/// Attempts a snapshot read without waiting on authoritative runtime state.
/// A busy state causes an observer-only retry instead of a lost publish cycle.
pub(crate) fn try_refresh_operator_snapshot(
    state: &Mutex<RuntimeState>,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    published: &RwLock<OperatorSnapshot>,
    #[cfg(feature = "roadmap-5e")] observation: &ObservationPipeline,
) -> bool {
    let Ok(state) = state.try_lock() else {
        return false;
    };
    let evidence = evidence.status();
    let next = snapshot_with_evidence(&state, projection.snapshot(), projection.drops(), evidence);
    drop(state);
    #[cfg(feature = "roadmap-5e")]
    let next = {
        let mut next = next;
        next.observation_appendix = match observation.try_operator_appendix_for_core(&next) {
            ObservationAppendixRead::Ready(appendix) => appendix,
            ObservationAppendixRead::Delayed => return false,
        };
        next
    };
    publish_operator_cache(published, next);
    true
}
