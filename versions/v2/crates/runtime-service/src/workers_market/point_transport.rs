//! Captured OI envelope handoff; canonical acceptance remains owned by the parent.
use super::{
    CanonicalDepthRejection, EvidencePipeline, FuturesCompanions, ObservationPipeline,
    OperatorProjection, RuntimeState, accept_polled_event_inner,
};
use std::sync::{Arc, Mutex};
/// Preserve the actual OI source instance through the same canonical acceptance.
#[cfg(feature = "roadmap-5e")]
pub(crate) fn accept_polled_open_interest_event(
    state: &Arc<Mutex<RuntimeState>>,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    captured: Option<crate::market_worker_open_interest::slot::CapturedCurrentOiEvent>,
    observation: &ObservationPipeline,
) -> Option<CanonicalDepthRejection> {
    let (event, interest, source_time) = captured.map_or((None, None, None), |frame| {
        let time = frame.time_evidence();
        let (event, binding) = frame.into_parts();
        (Some(event), Some(binding), time)
    });
    accept_polled_event_inner(
        state,
        projection,
        evidence,
        event,
        FuturesCompanions {
            interest,
            source_time,
            ..Default::default()
        },
        observation,
    )
}
