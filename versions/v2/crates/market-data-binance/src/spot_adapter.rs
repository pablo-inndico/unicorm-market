use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use tungstenite::Message;
use v2_runtime_core::{LatencyDistribution, LatencyWindow, MarketEvent};

use crate::futures_worker::Failure;
use crate::spot_watch::SpotWatch;
use crate::{
    AdapterStatus, AdapterTelemetry, ConnectionState, SourceProvenance, SourceProvenanceAuthority,
    event_receive_lag, now_us, parse_spot_event, publish_event,
};

#[derive(Clone, Debug, PartialEq)]
pub struct SpotAdapterConfig {
    pub symbol: String,
    pub channel_capacity: usize,
    pub endpoint: String,
    pub reconnect_limit: u32,
    pub reconnect_backoff: Duration,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    /// Longest silence tolerated on an established stream, and the bound for
    /// TCP establishment and the WebSocket handshake.
    pub stream_idle_limit: Option<Duration>,
    /// Per-stream silence limits; none by default.
    pub stream_silence: crate::SpotSilenceLimits,
}

/// `bookTicker` on a liquid pair updates many times a second; this much
/// silence means a half-open socket, which would otherwise block forever.
pub const SPOT_STREAM_IDLE_LIMIT: Duration = Duration::from_secs(10);

impl SpotAdapterConfig {
    #[must_use]
    pub fn btcusdt() -> Self {
        Self {
            symbol: "BTCUSDT".to_owned(),
            channel_capacity: 1_024,
            endpoint: "wss://stream.binance.com:9443/stream".to_owned(),
            reconnect_limit: 8,
            reconnect_backoff: Duration::from_millis(250),
            source_revision: 0,
            source_fingerprint: 0,
            stream_idle_limit: Some(SPOT_STREAM_IDLE_LIMIT),
            stream_silence: crate::SpotSilenceLimits::NONE,
        }
    }
}

pub struct BinanceSpotAdapter {
    receiver: Receiver<MarketEvent>,
    pub(crate) stop: Arc<AtomicBool>,
    provenance: SourceProvenanceAuthority,
    pub(crate) status: AdapterStatus,
    pub(crate) telemetry: Arc<AdapterTelemetry>,
    receive_latency: LatencyWindow,
}

impl BinanceSpotAdapter {
    pub fn start(config: SpotAdapterConfig) -> Result<Self, String> {
        let provenance =
            SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint);
        Self::start_with_provenance_authority(config, provenance)
    }

    /// Start with the Settings identity authority shared by runtime sources.
    pub fn start_with_provenance_authority(
        config: SpotAdapterConfig,
        provenance: SourceProvenanceAuthority,
    ) -> Result<Self, String> {
        if config.symbol.trim().is_empty() || config.channel_capacity == 0 {
            return Err("invalid spot adapter configuration".to_owned());
        }
        if provenance.load()
            != SourceProvenance::new(config.source_revision, config.source_fingerprint)
        {
            return Err("spot provenance differs from configuration".to_owned());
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
        let status = AdapterStatus {
            symbol: config.symbol.to_ascii_uppercase(),
            state: ConnectionState::Connecting,
            source: "binance-public-spot".to_owned(),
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
            .name("v2-market-data-binance-spot".to_owned())
            .spawn(move || {
                run(
                    config,
                    sender,
                    worker_stop,
                    worker_telemetry,
                    worker_provenance,
                );
            })
            .map_err(|error| format!("cannot start spot worker: {error}"))?;
        Ok(Self {
            receiver,
            stop,
            provenance,
            status,
            telemetry,
            receive_latency: LatencyWindow::new(2_048),
        })
    }

    pub fn poll(&mut self) -> Result<Option<MarketEvent>, String> {
        match self.receiver.try_recv() {
            Ok(event) => {
                self.telemetry.depth.fetch_sub(1, Ordering::Relaxed);
                let observed_at = now_us();
                self.status.observed_cadence_us = (self.status.last_event_us > 0)
                    .then(|| observed_at.saturating_sub(self.status.last_event_us));
                self.status.last_event_us = observed_at;
                match event_receive_lag(&event) {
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
        status.channel_depth = self.telemetry.depth.load(Ordering::Relaxed) as usize;
        status.channel_high_water = self.telemetry.high_water.load(Ordering::Relaxed) as usize;
        status.drops = self.telemetry.drops.load(Ordering::Relaxed);
        status.recovery_attempts = self.telemetry.recovery_attempts.load(Ordering::Relaxed);
        (status.recovery_cause, status.recovery_detail) = self.telemetry.recovery_explanation();
        status
    }

    #[must_use]
    pub fn source_provenance(&self) -> SourceProvenance {
        self.provenance.load()
    }
}

impl Drop for BinanceSpotAdapter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn run(
    config: SpotAdapterConfig,
    sender: SyncSender<MarketEvent>,
    stop: Arc<AtomicBool>,
    telemetry: Arc<AdapterTelemetry>,
    provenance: SourceProvenanceAuthority,
) {
    let mut attempts = 0;
    while !stop.load(Ordering::Acquire) && attempts <= config.reconnect_limit {
        telemetry
            .recovery_started_us
            .store(now_us(), Ordering::Relaxed);
        let Err(failure) = stream(&config, &sender, &stop, &telemetry, &provenance) else {
            break;
        };
        // A session that delivered data restores the budget, as on the futures
        // routes: only consecutive failed bootstraps retire the spot worker.
        if telemetry.recovery_started_us.load(Ordering::Relaxed) == 0 {
            attempts = 0;
        }
        telemetry.record_recovery(failure.code(), failure.detail());
        attempts += 1;
        telemetry.reconnects.fetch_add(1, Ordering::Relaxed);
        if attempts <= config.reconnect_limit {
            thread::sleep(config.reconnect_backoff.saturating_mul(attempts));
        } else {
            telemetry.retries_exhausted.store(true, Ordering::Release);
        }
    }
}

fn stream(
    config: &SpotAdapterConfig,
    sender: &SyncSender<MarketEvent>,
    stop: &AtomicBool,
    telemetry: &AdapterTelemetry,
    provenance: &SourceProvenanceAuthority,
) -> Result<(), Failure> {
    let establish = config
        .stream_idle_limit
        .map_or(crate::adapter_contract::FUTURES_TRANSPORT_TIMEOUT, |idle| {
            idle.min(crate::adapter_contract::FUTURES_TRANSPORT_TIMEOUT)
        });
    let mut socket = crate::futures_worker::connect_bounded(&config.endpoint, establish)?;
    let symbol = config.symbol.to_ascii_lowercase();
    socket
        .send(Message::Text(
            json!({
                "method":"SUBSCRIBE",
                "params":[format!("{symbol}@aggTrade"), format!("{symbol}@bookTicker")],
                "id":1
            })
            .to_string(),
        ))
        .map_err(|error| Failure::transport(error.to_string()))?;
    crate::futures_worker::set_stream_read_timeout(&mut socket, config.stream_idle_limit)?;
    let mut streams = SpotWatch::new(config.stream_silence, &symbol, Instant::now());
    while !stop.load(Ordering::Acquire) {
        let message = socket
            .read()
            .map_err(|error| Failure::transport(error.to_string()))?;
        if let Message::Text(text) = message {
            let parsed = parse_stream_event_with_provenance(&text, now_us(), provenance);
            match parsed {
                Ok(Some(event)) => {
                    if telemetry.recovery_started_us.swap(0, Ordering::Relaxed) != 0 {
                        telemetry.recovery_cause.store(0, Ordering::Relaxed);
                    }
                    streams.observe(&event, Instant::now());
                    let _ = publish_event(sender, event, telemetry);
                }
                Ok(None) => {}
                Err(error) => {
                    telemetry.parse_errors.fetch_add(1, Ordering::Relaxed);
                    return Err(Failure::parse(error));
                }
            }
        }
        streams.check(Instant::now())?;
    }
    Ok(())
}

pub(crate) fn parse_stream_event_with_provenance(
    payload: &str,
    received_time_us: u64,
    provenance: &SourceProvenanceAuthority,
) -> Result<Option<MarketEvent>, String> {
    let provenance = provenance.load();
    parse_spot_event(
        payload,
        received_time_us,
        provenance.source_revision,
        provenance.source_fingerprint,
    )
}
