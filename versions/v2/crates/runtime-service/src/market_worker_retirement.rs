use std::sync::{Arc, Mutex};

use v2_market_data_binance::{
    AdapterLossBoundary, AdapterStatus, BinancePublicAdapter, ConnectionState,
};
use v2_market_dataset::DatasetLossAttribution;

use crate::{
    RuntimeState,
    evidence_pipeline::EvidencePipeline,
    market_worker::MarketWorker,
    now_us,
    workers_market::{depth_loss_attribution, publish_loss, source_loss_attribution},
};

const RETIRED_DEPTH_CAPACITY: usize = 4;

pub(crate) struct RetiredDepthAdapter {
    adapter: BinancePublicAdapter,
    observed_overflows: u64,
}

impl RetiredDepthAdapter {
    fn new(adapter: BinancePublicAdapter, observed_overflows: u64) -> Self {
        Self {
            adapter,
            observed_overflows,
        }
    }

    fn drain(&mut self, state: &Arc<Mutex<RuntimeState>>, evidence: &EvidencePipeline) -> bool {
        let _ = self.adapter.poll();
        let status = self.adapter.status();
        let disconnected = worker_disconnected(&status);
        let facts = retirement_loss_facts(
            &status,
            self.adapter.drain_loss_boundaries(),
            self.observed_overflows,
            now_us(),
        );
        self.observed_overflows = status.loss_lineage_overflows;
        for fact in facts {
            publish_loss(state, evidence, fact);
        }
        disconnected
    }
}

fn worker_disconnected(status: &AdapterStatus) -> bool {
    status.state == ConnectionState::Unavailable
        && status.reason.as_deref() == Some("worker disconnected")
}

/// True once an active adapter's network worker has exited for good.
///
/// Adapters retire their worker after consecutive failed attempts; the owner
/// must then release the slot so `ensure_adapters` starts a newer generation.
pub(crate) fn source_worker_exited(status: &AdapterStatus) -> bool {
    status.state == ConnectionState::Unavailable
        && matches!(
            status.reason.as_deref(),
            Some("worker disconnected" | "spot worker disconnected")
        )
}

impl MarketWorker {
    pub(crate) fn retire_active_depth(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        evidence: &EvidencePipeline,
    ) {
        let Some(adapter) = self.public_adapter.take() else {
            return;
        };
        let status = adapter.status();
        self.depth_generations.observe(status.source_generation);
        adapter.stop();
        let mut retired = RetiredDepthAdapter::new(adapter, self.observed_depth_loss_overflows);
        let disconnected = retired.drain(state, evidence);
        if disconnected {
            return;
        }
        if self.retired_depth_adapters.len() < RETIRED_DEPTH_CAPACITY {
            self.retired_depth_adapters.push(retired);
            return;
        }
        publish_loss(
            state,
            evidence,
            source_loss_attribution(
                "adapter-retirement-capacity-overflow",
                &status.source,
                &status.symbol,
                "depth",
                1,
                now_us(),
            ),
        );
    }

    pub(crate) fn poll_retired_depth(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        evidence: &EvidencePipeline,
    ) {
        self.retired_depth_adapters
            .retain_mut(|retired| !retired.drain(state, evidence));
    }
}

fn retirement_loss_facts(
    status: &AdapterStatus,
    boundaries: Vec<AdapterLossBoundary>,
    observed_overflows: u64,
    observed_at_us: u64,
) -> Vec<DatasetLossAttribution> {
    let mut facts = boundaries
        .iter()
        .map(|boundary| depth_loss_attribution(status, boundary, observed_at_us))
        .collect::<Vec<_>>();
    let overflow = status
        .loss_lineage_overflows
        .saturating_sub(observed_overflows);
    if overflow > 0 {
        facts.push(source_loss_attribution(
            "adapter-retirement-lineage-overflow",
            &status.source,
            &status.symbol,
            "depth",
            overflow,
            observed_at_us,
        ));
    }
    facts
}

#[cfg(test)]
mod spec {
    use super::*;
    use v2_market_data_binance::ConnectionState;
    use v2_runtime_core::LatencyDistribution;

    #[test]
    fn retirement_preserves_each_exact_boundary_and_explicit_overflow() {
        let status = AdapterStatus {
            symbol: "BTCUSDT".to_owned(),
            state: ConnectionState::Recovering,
            source: "binance-public-futures".to_owned(),
            last_event_us: 0,
            last_sequence: 0,
            received_events: 0,
            parse_errors: 0,
            reconnects: 0,
            recovery_attempts: 0,
            reason: None,
            receive_lag_us: 0,
            receive_latency: LatencyDistribution::default(),
            observed_cadence_us: None,
            channel_capacity: 1,
            channel_depth: 0,
            channel_high_water: 0,
            drops: 0,
            source_generation: 9,
            last_first_update_id: 0,
            last_previous_final_update_id: 0,
            loss_boundaries: 5,
            loss_source_generation: 8,
            loss_first_update_id: 201,
            loss_final_update_id: 203,
            loss_previous_final_update_id: 200,
            loss_lineage_overflows: 3,
            recovery_age_us: 0,
            recovery_cause: Some("sequence".to_owned()),
            recovery_detail: None,
        };
        let boundaries = vec![
            AdapterLossBoundary {
                boundary_id: 1,
                cause: "sequence".to_owned(),
                source_generation: 7,
                first_update_id: 101,
                final_update_id: 105,
                previous_final_update_id: Some(100),
            },
            AdapterLossBoundary {
                boundary_id: 2,
                cause: "sequence".to_owned(),
                source_generation: 8,
                first_update_id: 201,
                final_update_id: 203,
                previous_final_update_id: Some(200),
            },
        ];
        let facts = retirement_loss_facts(&status, boundaries, 1, 500);

        assert_eq!(facts.len(), 3);
        assert_eq!(facts[0].source_generation, 7);
        assert_eq!(facts[0].first_sequence, 101);
        assert_eq!(facts[0].final_sequence, 105);
        assert_eq!(facts[1].source_generation, 8);
        assert_eq!(facts[1].previous_sequence, Some(200));
        assert_eq!(facts[2].stage, "adapter-retirement-lineage-overflow");
        assert_eq!(facts[2].count, 2);
    }

    #[test]
    fn unavailable_worker_status_terminates_retirement() {
        let mut status = AdapterStatus {
            symbol: "BTCUSDT".to_owned(),
            state: ConnectionState::Unavailable,
            source: "binance-public-futures".to_owned(),
            last_event_us: 0,
            last_sequence: 0,
            received_events: 0,
            parse_errors: 0,
            reconnects: 0,
            recovery_attempts: 0,
            reason: Some("worker disconnected".to_owned()),
            receive_lag_us: 0,
            receive_latency: LatencyDistribution::default(),
            observed_cadence_us: None,
            channel_capacity: 1,
            channel_depth: 0,
            channel_high_water: 0,
            drops: 0,
            source_generation: 9,
            last_first_update_id: 0,
            last_previous_final_update_id: 0,
            loss_boundaries: 0,
            loss_source_generation: 0,
            loss_first_update_id: 0,
            loss_final_update_id: 0,
            loss_previous_final_update_id: 0,
            loss_lineage_overflows: 0,
            recovery_age_us: 0,
            recovery_cause: None,
            recovery_detail: None,
        };
        assert!(worker_disconnected(&status));
        status.reason = Some("snapshot unavailable".to_owned());
        assert!(!worker_disconnected(&status));
    }
}
