use crate::{
    RuntimeState,
    evidence_pipeline::EvidencePipeline,
    market_worker::MarketWorker,
    now_us,
    operator_projection::OperatorProjection,
    workers_market::{publish_loss, source_loss_attribution},
};
use std::sync::{Arc, Mutex};

impl MarketWorker {
    pub(crate) fn poll_interest(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        projection: &OperatorProjection,
        evidence: &EvidencePipeline,
    ) -> bool {
        let Some(active) = self.interest_poller.as_ref() else {
            return false;
        };
        #[cfg(feature = "roadmap-5e")]
        let pending = active.transport().poll_with_time().ok().flatten();
        #[cfg(feature = "roadmap-5e")]
        let consumed = pending.is_some();
        #[cfg(feature = "roadmap-5e")]
        let (event, status) = (
            pending.and_then(|e| active.capture_with_time(e)),
            active.transport().status(),
        );
        #[cfg(not(feature = "roadmap-5e"))]
        let (event, status) = (active.poll().ok().flatten(), active.status());
        #[cfg(not(feature = "roadmap-5e"))]
        let consumed = event.is_some();
        #[cfg(feature = "roadmap-5e")]
        if let Some(settings) = self.applied_settings_snapshot.as_ref() {
            self.observation
                .update_current_open_interest_status_captured(
                    status.clone(),
                    active.binding().clone(),
                    settings,
                );
        }
        let losses = status.drops.saturating_sub(self.observed_interest_drops);
        self.observed_interest_drops = status.drops;
        if let Ok(mut runtime) = state.lock() {
            runtime.open_interest_status = Some(status);
        }
        if losses > 0 {
            let instrument = self
                .active_authority
                .as_ref()
                .and_then(|authority| authority.open_interest_config.as_ref())
                .map_or("UNKNOWN", |config| config.symbol.as_str());
            publish_loss(
                state,
                evidence,
                source_loss_attribution(
                    "open-interest-handoff",
                    "binance-open-interest",
                    instrument,
                    "open-interest",
                    losses,
                    now_us(),
                ),
            );
        }
        #[cfg(feature = "roadmap-5e")]
        let _ = crate::workers_market::accept_polled_open_interest_event(
            state,
            projection,
            evidence,
            event,
            &self.observation,
        );
        #[cfg(not(feature = "roadmap-5e"))]
        let _ = crate::workers_market::accept_polled_event(state, projection, evidence, event);
        consumed
    }
}
