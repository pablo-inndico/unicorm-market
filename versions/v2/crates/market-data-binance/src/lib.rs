use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};
use v2_runtime_core::{LatencyDistribution, LatencyWindow, MarketEvent};
mod adapter_contract;
mod adapter_health;
mod adapter_telemetry;
mod aggregate_trade;
mod clock;
mod drop_ledger;
mod futures_failure;
mod futures_stream;
mod futures_worker;
mod instrument_grid;
pub mod liquidation;
mod open_interest;
mod open_interest_contract;
mod open_interest_history;
mod parse_support;
mod parsing;
pub mod positioning;
mod reference_sampler;
pub mod rpi_depth;
mod sampled_worker;
mod spot_adapter;
mod spot_parsing;
#[cfg(test)]
mod spot_silence_spec;
mod spot_watch;
mod stream_watch;
mod subscription;
pub use adapter_contract::{
    AdapterConfig, AdapterLossBoundary, AdapterStatus, ConnectionState, FuturesMarketFamily,
    SourceGenerationClock, SourceProvenance, SourceProvenanceAuthority,
};
pub(crate) use adapter_telemetry::{
    AdapterTelemetry, PublicationAdmission, event_receive_lag, publish_event,
    publish_futures_event, record_admitted_depth, record_rejected_event,
};
pub use aggregate_trade::{
    AdapterPairIdentity, AggregateTradeCompanion, AggregateTradeCompanionDisposition,
    AggregateTradeIdentityProvenance, AggregateTradeRejection, AggregateTradeRejectionBoundary,
    MarkPriceCompanion, MarkPriceFrame, MarkPriceFrameKind, ParsedFuturesEvent,
    parse_event_with_companion, source_time,
};
pub(crate) use clock::now_us;
pub use drop_ledger::{AdapterDrops, AdapterMonitor, RouteHealth, SilenceRestarts};
pub use instrument_grid::parse_instrument_grid;
pub use open_interest::{OpenInterestPoller, bounded_backoff};
pub use open_interest_contract::{OpenInterestConfig, OpenInterestStatus};
pub use open_interest_history::{
    HistoricalOpenInterestBatch, HistoricalOpenInterestRequest, HistoricalOpenInterestRow,
    HistoricalOpenInterestSampler, HistoricalOpenInterestSamplerConfig,
    HistoricalOpenInterestStatus, ProviderReportedOpenInterestValue,
    parse_historical_open_interest_response,
};
pub use parsing::{
    parse_event, parse_event_with_grid, parse_event_with_source, parse_open_interest,
    parse_snapshot, parse_snapshot_with_grid,
};
pub use reference_sampler::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySample, FundingPolicySampler,
    FundingPolicySamplerConfig, ProviderBasisRequest, ProviderBasisResponse, ProviderBasisSampler,
    ProviderBasisSamplerConfig, parse_funding_policy_response, parse_provider_basis_response,
};
pub use sampled_worker::{SampledWorkerReason, SampledWorkerState, SampledWorkerStatus};
pub use spot_adapter::{BinanceSpotAdapter, SPOT_STREAM_IDLE_LIMIT, SpotAdapterConfig};
pub use spot_parsing::{SPOT_QUOTE_STREAM, parse_spot_event, spot_streams};
pub use spot_watch::SpotSilenceLimits;
pub(crate) use subscription::{event_matches_symbol, unique_stream_names};
pub use {adapter_health::AdapterHealth, stream_watch::StreamSilenceLimits};
/// Binance Futures separates order-book traffic from regular market streams.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FuturesStreamRoute {
    Public,
    Market,
}
/// Public streams supported by the adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Subscription {
    Trades,
    Depth,
    MarkPrice,
    Funding,
    Liquidations,
}
/// Non-blocking handle to a dedicated public market-data worker.
pub struct BinancePublicAdapter {
    receiver: Receiver<ParsedFuturesEvent>,
    stop: Arc<AtomicBool>,
    provenance: SourceProvenanceAuthority,
    status: AdapterStatus,
    telemetry: Arc<AdapterTelemetry>,
    receive_latency: LatencyWindow,
}
impl BinancePublicAdapter {
    /// Start the adapter worker. Network work happens outside the caller thread.
    pub fn start(config: AdapterConfig) -> Result<Self, String> {
        let clock = SourceGenerationClock::with_floor(config.generation_floor);
        Self::start_with_generation_clock(config, clock)
    }
    /// Start with a generation clock shared by overlapping adapter lifecycles.
    pub fn start_with_generation_clock(
        config: AdapterConfig,
        generation_clock: SourceGenerationClock,
    ) -> Result<Self, String> {
        let provenance =
            SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint);
        Self::start_with_generation_clock_and_provenance(config, generation_clock, provenance)
    }
    /// Start with runtime-shared generation and Settings identity authorities.
    pub fn start_with_generation_clock_and_provenance(
        config: AdapterConfig,
        generation_clock: SourceGenerationClock,
        provenance: SourceProvenanceAuthority,
    ) -> Result<Self, String> {
        if config.symbol.trim().is_empty()
            || AdapterPairIdentity::new(&config.pair).is_err()
            || config.channel_capacity == 0
            || config.subscriptions.is_empty()
        {
            return Err("invalid adapter configuration".to_owned());
        }
        if config
            .subscriptions
            .iter()
            .any(|subscription| subscription.route() != config.route)
        {
            return Err("subscription does not belong to configured futures route".to_owned());
        }
        if provenance.load()
            != SourceProvenance::new(config.source_revision, config.source_fingerprint)
        {
            return Err("adapter provenance differs from configuration".to_owned());
        }
        let (sender, receiver) = mpsc::sync_channel(config.channel_capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let telemetry = Arc::new(AdapterTelemetry::default());
        telemetry
            .capacity
            .store(config.channel_capacity as u64, Ordering::Relaxed);
        let worker_telemetry = Arc::clone(&telemetry);
        let worker_provenance = provenance.clone();
        let symbol = config.symbol.to_ascii_uppercase();
        let source = match config.route {
            FuturesStreamRoute::Public => "binance-public-futures",
            FuturesStreamRoute::Market => "binance-market-futures",
        };
        let status = AdapterStatus {
            symbol: symbol.clone(),
            state: ConnectionState::Connecting,
            source: source.to_owned(),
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
            channel_capacity: config.channel_capacity,
            channel_depth: 0,
            channel_high_water: 0,
            drops: 0,
            source_generation: 0,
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
        thread::Builder::new()
            .name(format!("v2-market-data-binance-{:?}", config.route))
            .spawn(move || {
                futures_worker::run_worker(
                    config,
                    sender,
                    worker_stop,
                    worker_telemetry,
                    generation_clock,
                    worker_provenance,
                );
            })
            .map_err(|error| format!("cannot start market-data worker: {error}"))?;
        Ok(Self {
            receiver,
            stop,
            provenance,
            status,
            telemetry,
            receive_latency: LatencyWindow::new(2_048),
        })
    }
    /// Poll without waiting for the network worker.
    pub fn poll(&mut self) -> Result<Option<MarketEvent>, String> {
        Ok(self.poll_with_companion()?.map(|event| event.event))
    }
    /// Poll one atomic canonical-plus-companion envelope without waiting.
    pub fn poll_with_companion(&mut self) -> Result<Option<ParsedFuturesEvent>, String> {
        match self.receiver.try_recv() {
            Ok(event) => {
                self.telemetry.depth.fetch_sub(1, Ordering::Relaxed);
                let observed_at = now_us();
                self.status.observed_cadence_us = (self.status.last_event_us > 0)
                    .then(|| observed_at.saturating_sub(self.status.last_event_us));
                self.status.last_event_us = observed_at;
                match event_receive_lag(&event.event) {
                    Some(lag) => {
                        self.status.receive_lag_us = lag;
                        self.receive_latency.observe(lag);
                    }
                    None => {
                        self.status.receive_lag_us = 0;
                        self.receive_latency.observe_clock_skew();
                    }
                }
                self.status.receive_latency = self.receive_latency.distribution();
                self.status.received_events += 1;
                if let MarketEvent::Depth(delta) = &event.event {
                    self.status.last_sequence = delta.final_update_id;
                }
                self.status.state = ConnectionState::Streaming;
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) => self.quiet_or_dead(false),
            Err(TryRecvError::Disconnected) => self.quiet_or_dead(true),
        }
    }
    #[must_use]
    pub fn status(&self) -> AdapterStatus {
        let mut status = self.status.clone();
        status.parse_errors = self.telemetry.parse_errors.load(Ordering::Relaxed);
        status.reconnects = self.telemetry.reconnects.load(Ordering::Relaxed);
        status.recovery_attempts = self.telemetry.recovery_attempts.load(Ordering::Relaxed);
        status.channel_depth = self.telemetry.depth.load(Ordering::Relaxed) as usize;
        status.channel_high_water = self.telemetry.high_water.load(Ordering::Relaxed) as usize;
        status.drops = self.telemetry.drops.load(Ordering::Relaxed);
        status.source_generation = self.telemetry.source_generation.load(Ordering::Relaxed);
        status.last_first_update_id = self.telemetry.last_first_update_id.load(Ordering::Relaxed);
        status.last_sequence = self
            .telemetry
            .last_final_update_id
            .load(Ordering::Relaxed)
            .max(status.last_sequence);
        status.last_previous_final_update_id = self
            .telemetry
            .last_previous_final_update_id
            .load(Ordering::Relaxed);
        status.loss_boundaries = self.telemetry.loss_boundaries.load(Ordering::Relaxed);
        status.loss_source_generation = self
            .telemetry
            .loss_source_generation
            .load(Ordering::Relaxed);
        status.loss_first_update_id = self.telemetry.loss_first_update_id.load(Ordering::Relaxed);
        status.loss_final_update_id = self.telemetry.loss_final_update_id.load(Ordering::Relaxed);
        status.loss_previous_final_update_id = self
            .telemetry
            .loss_previous_final_update_id
            .load(Ordering::Relaxed);
        status.loss_lineage_overflows = self
            .telemetry
            .loss_lineage_overflows
            .load(Ordering::Relaxed);
        let recovery_started = self.telemetry.recovery_started_us.load(Ordering::Relaxed);
        status.recovery_age_us = if recovery_started > 0 {
            now_us().saturating_sub(recovery_started)
        } else {
            0
        };
        (status.recovery_cause, status.recovery_detail) = self.telemetry.recovery_explanation();
        status
    }
    /// Drains exact recovery boundaries without waiting for the network worker.
    pub fn drain_loss_boundaries(&self) -> Vec<AdapterLossBoundary> {
        self.telemetry.drain_loss_boundaries()
    }
    #[must_use]
    pub fn source_provenance(&self) -> SourceProvenance {
        self.provenance.load()
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
}
#[cfg(test)]
#[path = "spec.rs"]
mod spec;
