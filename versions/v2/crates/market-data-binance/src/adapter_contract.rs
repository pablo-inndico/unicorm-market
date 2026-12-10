use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use v2_runtime_core::{InstrumentGrid, LatencyDistribution};

use crate::{FuturesStreamRoute, Subscription};

/// Binance derivatives family fixed by the configured transport route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FuturesMarketFamily {
    UsdM,
    CoinM,
}

/// One coherent Settings identity applied at an external adapter boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceProvenance {
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl SourceProvenance {
    #[must_use]
    pub const fn new(source_revision: u64, source_fingerprint: u64) -> Self {
        Self {
            source_revision,
            source_fingerprint,
        }
    }
}

#[derive(Debug)]
struct SourceProvenanceState {
    sequence: AtomicU64,
    source_revision: AtomicU64,
    source_fingerprint: AtomicU64,
}

/// Lock-free authority that prevents a torn revision/fingerprint pair.
///
/// Updates are rare control-plane operations. Readers run at normalization
/// boundaries and retry only when an update overlaps their atomic reads.
#[derive(Clone, Debug)]
pub struct SourceProvenanceAuthority {
    state: Arc<SourceProvenanceState>,
}

impl SourceProvenanceAuthority {
    #[must_use]
    pub fn new(source_revision: u64, source_fingerprint: u64) -> Self {
        Self {
            state: Arc::new(SourceProvenanceState {
                sequence: AtomicU64::new(0),
                source_revision: AtomicU64::new(source_revision),
                source_fingerprint: AtomicU64::new(source_fingerprint),
            }),
        }
    }

    /// Replace the complete Settings identity without restarting transport.
    pub fn update(&self, source_revision: u64, source_fingerprint: u64) {
        let sequence = loop {
            let current = self.state.sequence.load(Ordering::SeqCst);
            if current & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            if self
                .state
                .sequence
                .compare_exchange(
                    current,
                    current.wrapping_add(1),
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                )
                .is_ok()
            {
                break current;
            }
        };
        self.state
            .source_revision
            .store(source_revision, Ordering::SeqCst);
        self.state
            .source_fingerprint
            .store(source_fingerprint, Ordering::SeqCst);
        self.state
            .sequence
            .store(sequence.wrapping_add(2), Ordering::SeqCst);
    }

    #[must_use]
    pub fn load(&self) -> SourceProvenance {
        loop {
            let before = self.state.sequence.load(Ordering::SeqCst);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let value = SourceProvenance::new(
                self.state.source_revision.load(Ordering::SeqCst),
                self.state.source_fingerprint.load(Ordering::SeqCst),
            );
            let after = self.state.sequence.load(Ordering::SeqCst);
            if before == after {
                return value;
            }
        }
    }
}

/// Shared monotonic source-generation authority for overlapping adapter
/// lifecycles. A replacement and its retiring predecessor must share this
/// clock so that neither can reuse the other's generation.
#[derive(Clone, Debug, Default)]
pub struct SourceGenerationClock {
    high_water: Arc<AtomicU64>,
}

impl SourceGenerationClock {
    #[must_use]
    pub fn with_floor(floor: u64) -> Self {
        let clock = Self::default();
        clock.observe(floor);
        clock
    }

    pub fn observe(&self, generation: u64) {
        self.high_water.fetch_max(generation, Ordering::AcqRel);
    }

    #[must_use]
    pub fn high_water(&self) -> u64 {
        self.high_water.load(Ordering::Acquire)
    }

    #[must_use]
    pub(crate) fn next_after(&self, floor: u64) -> u64 {
        self.observe(floor);
        self.high_water
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.checked_add(1)
            })
            .expect("source generation space exhausted")
            + 1
    }
}

/// Adapter lifecycle and book-source state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Streaming,
    GapDetected,
    Stale,
    Recovering,
    Unavailable,
}

/// One ordered adapter recovery boundary. Zero sequence fields explicitly mean
/// that the failure was not caused by a sequence-bearing depth event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterLossBoundary {
    pub boundary_id: u64,
    pub cause: String,
    pub source_generation: u64,
    pub first_update_id: u64,
    pub final_update_id: u64,
    pub previous_final_update_id: Option<u64>,
}

/// Runtime-provided adapter telemetry.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterStatus {
    pub symbol: String,
    pub state: ConnectionState,
    pub source: String,
    pub last_event_us: u64,
    pub last_sequence: u64,
    pub received_events: u64,
    pub parse_errors: u64,
    pub reconnects: u64,
    pub recovery_attempts: u64,
    pub reason: Option<String>,
    pub receive_lag_us: u64,
    pub receive_latency: LatencyDistribution,
    pub observed_cadence_us: Option<u64>,
    pub channel_capacity: usize,
    pub channel_depth: usize,
    pub channel_high_water: usize,
    pub drops: u64,
    pub source_generation: u64,
    pub last_first_update_id: u64,
    pub last_previous_final_update_id: u64,
    pub loss_boundaries: u64,
    pub loss_source_generation: u64,
    pub loss_first_update_id: u64,
    pub loss_final_update_id: u64,
    pub loss_previous_final_update_id: u64,
    pub loss_lineage_overflows: u64,
    pub recovery_age_us: u64,
    pub recovery_cause: Option<String>,
    pub recovery_detail: Option<String>,
}

/// Configuration for a bounded public-data adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterConfig {
    pub symbol: String,
    pub pair: String,
    pub market_family: FuturesMarketFamily,
    pub route: FuturesStreamRoute,
    pub subscriptions: Vec<Subscription>,
    pub channel_capacity: usize,
    pub endpoint: String,
    pub snapshot_endpoint: String,
    pub exchange_info_endpoint: String,
    pub reconnect_limit: u32,
    pub reconnect_backoff: Duration,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    /// Last source generation already observed by the canonical owner.
    /// The first generation emitted by this adapter is strictly greater.
    pub generation_floor: u64,
    /// Longest silence tolerated on an established stream before the attempt
    /// fails as a transport loss. `None` keeps a quiet route open indefinitely.
    pub stream_idle_limit: Option<Duration>,
    /// Bound for TCP establishment, WebSocket handshake, and each REST request.
    pub transport_timeout: Duration,
    /// Grid the canonical owner already holds; skips exchangeInfo until a snapshot misfits it.
    pub known_grid: Option<InstrumentGrid>,
}

impl AdapterConfig {
    #[must_use]
    pub fn btcusdt() -> Self {
        Self {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            route: FuturesStreamRoute::Public,
            subscriptions: vec![Subscription::Depth],
            channel_capacity: 1024,
            endpoint: "wss://fstream.binance.com/public/stream".to_owned(),
            snapshot_endpoint: "https://fapi.binance.com/fapi/v1/depth".to_owned(),
            exchange_info_endpoint: "https://fapi.binance.com/fapi/v1/exchangeInfo".to_owned(),
            reconnect_limit: 8,
            reconnect_backoff: Duration::from_millis(250),
            source_revision: 0,
            source_fingerprint: 0,
            generation_floor: 0,
            stream_idle_limit: Some(PUBLIC_DEPTH_IDLE_LIMIT),
            transport_timeout: FUTURES_TRANSPORT_TIMEOUT,
            known_grid: None,
        }
    }

    #[must_use]
    pub fn btcusdt_market() -> Self {
        Self {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            route: FuturesStreamRoute::Market,
            subscriptions: vec![
                Subscription::Trades,
                Subscription::MarkPrice,
                Subscription::Liquidations,
            ],
            channel_capacity: 1024,
            endpoint: "wss://fstream.binance.com/market/stream".to_owned(),
            snapshot_endpoint: "https://fapi.binance.com/fapi/v1/depth".to_owned(),
            exchange_info_endpoint: "https://fapi.binance.com/fapi/v1/exchangeInfo".to_owned(),
            reconnect_limit: 8,
            reconnect_backoff: Duration::from_millis(250),
            source_revision: 0,
            source_fingerprint: 0,
            generation_floor: 0,
            stream_idle_limit: Some(crate::subscription::MARK_PRICE_IDLE_LIMIT),
            transport_timeout: FUTURES_TRANSPORT_TIMEOUT,
            known_grid: None,
        }
    }
}

/// A continuously updating diff-depth stream that is silent this long is dead.
///
/// The route subscribes `@depth@100ms`, so 5 s is 50 missed frames. The bound
/// must keep one worst-case recovery inside the study's 30 s native watchdog
/// (see `recovery_budget_spec` in the runtime service).
pub const PUBLIC_DEPTH_IDLE_LIMIT: Duration = Duration::from_secs(5);
/// Mirrors the RPI transport policy establishment and request bounds.
pub const FUTURES_TRANSPORT_TIMEOUT: Duration = Duration::from_secs(5);
