#[cfg(all(test, unix, feature = "roadmap-5e"))]
use crate::observation_pipeline_spec::processing_timing_spec::all_owner;
#[cfg(feature = "roadmap-5e")]
mod point_transport;
#[cfg(feature = "roadmap-5e")]
use crate::observation_pipeline::ObservationPipeline;
use crate::{
    RuntimeState,
    evidence_pipeline::{EvidenceLossWorkItem, EvidencePipeline, EvidenceWorkItem},
    market_adapter_control::stamp_provenance,
    operator_projection::OperatorProjection,
};
#[cfg(feature = "roadmap-5e")]
pub(crate) use point_transport::accept_polled_open_interest_event;
use std::sync::{Arc, Mutex};
#[cfg(feature = "roadmap-5e")]
use v2_market_data_binance::AggregateTradeCompanionDisposition;
use v2_market_data_binance::{AdapterLossBoundary, AdapterStatus};
use v2_market_dataset::DatasetLossAttribution;
use v2_runtime_core::{MarketApplyOutcome, MarketEvent, SessionRuntime};
#[cfg(feature = "roadmap-5e")]
#[derive(Default)]
struct FuturesCompanions {
    source_time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
    trade: Option<AggregateTradeCompanionDisposition>,
    liquidation: Option<v2_market_data_binance::liquidation::LiquidationCompanionDisposition>,
    mark: Option<v2_market_data_binance::MarkPriceCompanion>,
    interest: Option<crate::market_worker_open_interest::slot::CurrentOiSourceBinding>,
    from_transport: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CanonicalDepthRejection {
    pub(crate) source_generation: u64,
    pub(crate) first_update_id: u64,
    pub(crate) final_update_id: u64,
    pub(crate) previous_final_update_id: Option<u64>,
    pub(crate) reason: String,
}
pub(crate) fn publish_loss(
    state: &Arc<Mutex<RuntimeState>>,
    evidence: &EvidencePipeline,
    mut attribution: DatasetLossAttribution,
) {
    let item = state.lock().ok().and_then(|state| {
        let settings = state.runtime.applied_settings_snapshot()?.clone();
        attribution.source_revision = settings.revision();
        attribution.source_fingerprint = settings.fingerprint();
        Some(EvidenceLossWorkItem {
            attribution,
            context: state.runtime.context_snapshot(),
            settings,
        })
    });
    if let Some(item) = item {
        evidence.try_publish_loss(item);
    }
}
pub(crate) fn depth_loss_attribution(
    status: &AdapterStatus,
    boundary: &AdapterLossBoundary,
    observed_at_us: u64,
) -> DatasetLossAttribution {
    DatasetLossAttribution {
        stage: format!("adapter-depth-{}", boundary.cause),
        source: status.source.clone(),
        instrument: status.symbol.clone(),
        event_family: "depth".to_owned(),
        source_generation: boundary.source_generation,
        first_sequence: boundary.first_update_id,
        final_sequence: boundary.final_update_id,
        previous_sequence: boundary.previous_final_update_id,
        count: 1,
        observed_at_us,
        source_revision: 0,
        source_fingerprint: 0,
    }
}
pub(crate) fn source_loss_attribution(
    stage: &str,
    source: &str,
    instrument: &str,
    event_family: &str,
    count: u64,
    observed_at_us: u64,
) -> DatasetLossAttribution {
    DatasetLossAttribution {
        stage: stage.to_owned(),
        source: source.to_owned(),
        instrument: instrument.to_owned(),
        event_family: event_family.to_owned(),
        source_generation: 0,
        first_sequence: 0,
        final_sequence: 0,
        previous_sequence: None,
        count,
        observed_at_us,
        source_revision: 0,
        source_fingerprint: 0,
    }
}
pub(crate) fn accept_polled_event(
    state: &Arc<Mutex<RuntimeState>>,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    event: Option<MarketEvent>,
    #[cfg(feature = "roadmap-5e")] companion: Option<AggregateTradeCompanionDisposition>,
    #[cfg(feature = "roadmap-5e")] observation_pipeline: &ObservationPipeline,
) -> Option<CanonicalDepthRejection> {
    accept_polled_event_inner(
        state,
        projection,
        evidence,
        event,
        #[cfg(feature = "roadmap-5e")]
        FuturesCompanions {
            trade: companion,
            ..Default::default()
        },
        #[cfg(feature = "roadmap-5e")]
        observation_pipeline,
    )
}
/// Retain all sibling facts until the common canonical acceptance boundary.
pub(crate) fn accept_polled_futures_event(
    state: &Arc<Mutex<RuntimeState>>,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    envelope: Option<v2_market_data_binance::ParsedFuturesEvent>,
    #[cfg(feature = "roadmap-5e")] observation_pipeline: &ObservationPipeline,
) -> Option<CanonicalDepthRejection> {
    let (event, companion, liquidation, mark, source_time) =
        envelope.map_or((None, None, None, None, None), |v| {
            (
                Some(v.event),
                Some(v.companion),
                v.liquidation,
                v.mark,
                v.source_time,
            )
        });
    #[cfg(not(feature = "roadmap-5e"))]
    let _ = (companion, liquidation, mark, source_time);
    accept_polled_event_inner(
        state,
        projection,
        evidence,
        event,
        #[cfg(feature = "roadmap-5e")]
        FuturesCompanions {
            trade: companion,
            liquidation,
            mark,
            from_transport: true,
            source_time,
            ..Default::default()
        },
        #[cfg(feature = "roadmap-5e")]
        observation_pipeline,
    )
}
fn accept_polled_event_inner(
    state: &Arc<Mutex<RuntimeState>>,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    event: Option<MarketEvent>,
    #[cfg(feature = "roadmap-5e")] mut siblings: FuturesCompanions,
    #[cfg(feature = "roadmap-5e")] observation_pipeline: &ObservationPipeline,
) -> Option<CanonicalDepthRejection> {
    let mut observation = None;
    let mut evidence_item = None;
    let mut rejection = None;
    if let Ok(mut state) = state.lock() {
        if let Some(mut event) = event {
            if let Some(settings) = state.runtime.applied_settings_snapshot() {
                let source_revision = settings.revision();
                let source_fingerprint = settings.fingerprint();
                stamp_provenance(&mut event, source_revision, source_fingerprint);
                #[cfg(feature = "roadmap-5e")]
                crate::observation_pipeline::liquidation::restamp(
                    &mut siblings.liquidation,
                    settings,
                );
                #[cfg(feature = "roadmap-5e")]
                crate::observation_pipeline::mark_transport::restamp(&mut siblings.mark, settings);
                #[cfg(feature = "roadmap-5e")]
                if let Some(AggregateTradeCompanionDisposition::Available(companion)) =
                    siblings.trade.as_mut()
                {
                    companion.source_revision = source_revision;
                    companion.source_fingerprint = source_fingerprint;
                }
            }
            let outcome = state.runtime.accept_market_input(&event);
            if outcome == Ok(MarketApplyOutcome::Accepted) {
                observation = state.runtime.market_observation();
                if let Some(settings) = state.runtime.applied_settings_snapshot().cloned() {
                    evidence_item = Some(EvidenceWorkItem {
                        event,
                        market: state.runtime.market_snapshot(),
                        context: state.runtime.context_snapshot(),
                        settings,
                    });
                }
            } else if let Some((generation, first, last, previous)) = depth_identity(&event) {
                let market = state.runtime.market_snapshot();
                rejection = Some(CanonicalDepthRejection {
                    source_generation: generation,
                    first_update_id: first,
                    final_update_id: last,
                    previous_final_update_id: previous,
                    reason: market.loss_reason.unwrap_or_else(|| {
                        format!("canonical depth admission returned {outcome:?}")
                    }),
                });
                observation = state.runtime.market_observation();
            }
        }
    }
    #[cfg(feature = "roadmap-5e")]
    if let Some(item) = evidence_item.as_ref() {
        #[cfg(all(test, unix))]
        let _timing = all_owner::handoff(&item.event, &item.settings);
        if let Some(interest) = siblings.interest {
            let _ = observation_pipeline.try_publish_accepted_open_interest(
                &item.event,
                interest,
                siblings.source_time,
                &item.settings,
            );
        } else if siblings.from_transport
            && matches!(
                &item.event,
                MarketEvent::MarkPrice(_) | MarketEvent::ReferencePrice(_)
            )
        {
            let _ = observation_pipeline.try_publish_accepted_mark(
                &item.event,
                siblings.mark,
                siblings.source_time,
                &item.settings,
            );
        } else if let Some(liquidation) = siblings.liquidation {
            let _ = observation_pipeline.try_publish_accepted_liquidation(
                &item.event,
                liquidation,
                &item.settings,
            );
        } else {
            let _ = observation_pipeline.try_publish_accepted_with_companion(
                &item.event,
                siblings.trade,
                &item.settings,
            );
        }
    }
    if let Some(item) = evidence_item {
        evidence.try_publish(item);
    }
    if let Some(observation) = observation {
        projection.try_publish(observation);
    }
    rejection
}
fn depth_identity(event: &MarketEvent) -> Option<(u64, u64, u64, Option<u64>)> {
    match event {
        MarketEvent::DepthSnapshot(value) => Some((
            value.source_generation,
            value.last_update_id,
            value.last_update_id,
            None,
        )),
        MarketEvent::Depth(value) => Some((
            value.source_generation,
            value.first_update_id,
            value.final_update_id,
            value.previous_final_update_id,
        )),
        _ => None,
    }
}
pub(crate) fn reconcile_depth_recovery(
    runtime: &mut SessionRuntime,
    status: &AdapterStatus,
    observed_loss_boundaries: &mut u64,
) -> bool {
    if status.loss_boundaries <= *observed_loss_boundaries {
        return false;
    }
    *observed_loss_boundaries = status.loss_boundaries;
    runtime.invalidate_depth_source(
        status
            .recovery_cause
            .as_deref()
            .unwrap_or("adapter loss boundary"),
    )
}
#[cfg(test)]
#[path = "workers_market_spec.rs"]
mod spec;
