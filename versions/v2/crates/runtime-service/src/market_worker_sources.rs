use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{
    RuntimeState,
    evidence_pipeline::EvidencePipeline,
    market_worker::MarketWorker,
    market_worker_retirement::source_worker_exited,
    now_us,
    operator_projection::OperatorProjection,
    workers_market::{
        accept_polled_event, accept_polled_futures_event, depth_loss_attribution, publish_loss,
        reconcile_depth_recovery, source_loss_attribution,
    },
};

pub(crate) fn clear_market_status(state: &mut RuntimeState) {
    state.market_status = None;
    state.futures_market_status = None;
    state.spot_status = None;
    state.open_interest_status = None;
}

impl MarketWorker {
    pub(crate) fn poll_sources(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        projection: &OperatorProjection,
        evidence: &EvidencePipeline,
    ) -> bool {
        // Evaluate every route before combining: busy depth must not skip Spot/OI.
        let depth = self.poll_depth(state, projection, evidence);
        let market = self.poll_futures_market(state, projection, evidence);
        let spot = self.poll_spot(state, projection, evidence);
        let interest = self.poll_interest(state, projection, evidence);
        depth || market || spot || interest
    }

    fn poll_depth(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        projection: &OperatorProjection,
        evidence: &EvidencePipeline,
    ) -> bool {
        let mut consumed = false;
        let mut canonical_rejected = false;
        let mut worker_exited = false;
        if let Some(active) = self.public_adapter.as_mut() {
            let event = active.poll().ok().flatten();
            consumed = event.is_some();
            let status = active.status();
            worker_exited = source_worker_exited(&status);
            let losses = active.drain_loss_boundaries();
            let overflow_count = status
                .loss_lineage_overflows
                .saturating_sub(self.observed_depth_loss_overflows);
            self.observed_depth_loss_overflows = status.loss_lineage_overflows;
            self.depth_generations.observe(status.source_generation);
            let mut recovery_observation = None;
            if let Ok(mut runtime) = state.lock() {
                if reconcile_depth_recovery(
                    &mut runtime.runtime,
                    &status,
                    &mut self.observed_depth_loss_boundaries,
                ) {
                    recovery_observation = runtime.runtime.market_observation();
                }
                runtime.market_status = Some(status.clone());
            }
            if let Some(observation) = recovery_observation {
                projection.try_publish(observation);
            }
            for boundary in losses {
                publish_loss(
                    state,
                    evidence,
                    depth_loss_attribution(&status, &boundary, now_us()),
                );
            }
            if overflow_count > 0 {
                publish_loss(
                    state,
                    evidence,
                    source_loss_attribution(
                        "adapter-depth-lineage-overflow",
                        &status.source,
                        &status.symbol,
                        "depth",
                        overflow_count,
                        now_us(),
                    ),
                );
            }
            if let Some(rejection) = accept_polled_event(
                state,
                projection,
                evidence,
                event,
                #[cfg(feature = "roadmap-5e")]
                None,
                #[cfg(feature = "roadmap-5e")]
                &self.observation,
            ) {
                canonical_rejected = true;
                self.depth_generations.observe(rejection.source_generation);
                let status = active.status();
                if let Ok(mut runtime) = state.lock() {
                    let mut rejected = status.clone();
                    rejected.loss_boundaries = rejected.loss_boundaries.saturating_add(1);
                    rejected.recovery_cause = Some(format!(
                        "canonical-rejection:{} U={} u={} pu={:?}",
                        rejection.reason,
                        rejection.first_update_id,
                        rejection.final_update_id,
                        rejection.previous_final_update_id
                    ));
                    runtime.market_status = Some(rejected);
                }
                let mut loss = source_loss_attribution(
                    "canonical-depth",
                    &status.source,
                    &status.symbol,
                    "depth",
                    1,
                    now_us(),
                );
                loss.source_generation = rejection.source_generation;
                loss.first_sequence = rejection.first_update_id;
                loss.final_sequence = rejection.final_update_id;
                loss.previous_sequence = rejection.previous_final_update_id;
                publish_loss(state, evidence, loss);
            }
        }
        let refresh_required = state
            .try_lock()
            .is_ok_and(|runtime| runtime.runtime.market_snapshot().deep_refresh_required);
        let deep_restart =
            refresh_required && self.last_deep_refresh.elapsed() >= Duration::from_secs(60);
        if deep_restart {
            self.last_deep_refresh = Instant::now();
        }
        // An exited worker never recovers by itself; retiring it lets
        // ensure_adapters start a strictly newer generation.
        if deep_restart || canonical_rejected || worker_exited {
            self.retire_active_depth(state, evidence);
            self.observed_depth_loss_boundaries = 0;
            self.observed_depth_loss_overflows = 0;
        }
        consumed
    }

    fn poll_futures_market(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        projection: &OperatorProjection,
        evidence: &EvidencePipeline,
    ) -> bool {
        let Some(active) = self.market_adapter.as_mut() else {
            return false;
        };
        let envelope = active.poll_with_companion().ok().flatten();
        let consumed = envelope.is_some();
        let status = active.status();
        let losses = status.drops.saturating_sub(self.observed_market_drops);
        self.observed_market_drops = status.drops;
        if let Ok(mut runtime) = state.lock() {
            runtime.futures_market_status = Some(status.clone());
        }
        if losses > 0 {
            publish_loss(
                state,
                evidence,
                source_loss_attribution(
                    "adapter-futures-market",
                    &status.source,
                    &status.symbol,
                    "futures-market-event",
                    losses,
                    now_us(),
                ),
            );
        }
        let _ = accept_polled_futures_event(
            state,
            projection,
            evidence,
            envelope,
            #[cfg(feature = "roadmap-5e")]
            &self.observation,
        );
        if source_worker_exited(&status) {
            self.market_adapter = None;
            self.observed_market_drops = 0;
        }
        consumed
    }

    fn poll_spot(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        projection: &OperatorProjection,
        evidence: &EvidencePipeline,
    ) -> bool {
        let Some(active) = self.spot_adapter.as_mut() else {
            return false;
        };
        let event = active.poll().ok().flatten();
        let consumed = event.is_some();
        let status = active.status();
        let losses = status.drops.saturating_sub(self.observed_spot_drops);
        self.observed_spot_drops = status.drops;
        if let Ok(mut runtime) = state.lock() {
            runtime.spot_status = Some(status.clone());
        }
        if losses > 0 {
            publish_loss(
                state,
                evidence,
                source_loss_attribution(
                    "adapter-spot",
                    &status.source,
                    &status.symbol,
                    "spot-market-event",
                    losses,
                    now_us(),
                ),
            );
        }
        let _ = accept_polled_event(
            state,
            projection,
            evidence,
            event,
            #[cfg(feature = "roadmap-5e")]
            None,
            #[cfg(feature = "roadmap-5e")]
            &self.observation,
        );
        if source_worker_exited(&status) {
            self.spot_adapter = None;
            self.observed_spot_drops = 0;
        }
        consumed
    }
}
