use std::{
    fmt,
    mem::size_of,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use v2_runtime_core::{ExactBookLevel, InstrumentGrid};

use super::metadata::{RpiDepthMetadataEndpoint, RpiDepthMetadataFilter};
use crate::FuturesMarketFamily;

pub const MAX_RPI_FRAME_BYTES: usize = 256 * 1024;
pub const MAX_RPI_REST_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_RPI_LEVELS_PER_SIDE: usize = 1_000;
pub const MAX_RPI_LEVEL_UPDATES: usize = 2_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthErrorCode {
    UnsupportedRoute,
    InvalidProviderValue,
    AmbiguousProviderMetadata,
    IdentityMismatch,
    OversizedPayload,
    Cancelled,
    Timeout,
    Transport,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthError {
    code: RpiDepthErrorCode,
    message: String,
}

impl RpiDepthError {
    pub(crate) fn new(code: RpiDepthErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub const fn code(&self) -> RpiDepthErrorCode {
        self.code
    }
}

impl fmt::Display for RpiDepthError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RpiDepthError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthIdentity {
    pub symbol: String,
    pub pair: String,
    pub market_family: FuturesMarketFamily,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl RpiDepthIdentity {
    pub(crate) fn with_provenance(&self, source_revision: u64, source_fingerprint: u64) -> Self {
        let mut identity = self.clone();
        identity.source_revision = source_revision;
        identity.source_fingerprint = source_fingerprint;
        identity
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthParseContext {
    pub identity: RpiDepthIdentity,
    pub source_generation: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub apply_ordinal: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthSnapshot {
    pub identity: RpiDepthIdentity,
    pub last_update_id: u64,
    pub event_time_us: u64,
    pub transaction_time_us: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub source_generation: u64,
    pub apply_ordinal: u64,
    pub grid: InstrumentGrid,
    pub metadata_fetch_time_us: u64,
    pub metadata_endpoint: RpiDepthMetadataEndpoint,
    pub price_filter: RpiDepthMetadataFilter,
    pub quantity_filter: RpiDepthMetadataFilter,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
    pub provider_hides_crossed_levels: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthDelta {
    pub identity: RpiDepthIdentity,
    pub event_time_us: u64,
    pub transaction_time_us: u64,
    pub first_update_id: u64,
    pub final_update_id: u64,
    pub previous_final_update_id: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub source_generation: u64,
    pub apply_ordinal: u64,
    pub grid: InstrumentGrid,
    pub metadata_fetch_time_us: u64,
    pub metadata_endpoint: RpiDepthMetadataEndpoint,
    pub price_filter: RpiDepthMetadataFilter,
    pub quantity_filter: RpiDepthMetadataFilter,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RpiDepthPayload {
    Snapshot(RpiDepthSnapshot),
    Delta(RpiDepthDelta),
}

impl RpiDepthPayload {
    #[must_use]
    pub fn charged_bytes(&self) -> usize {
        let (bids, asks) = match self {
            Self::Snapshot(value) => (&value.bids, &value.asks),
            Self::Delta(value) => (&value.bids, &value.asks),
        };
        size_of::<Self>()
            .saturating_add(bids.capacity().saturating_mul(size_of::<ExactBookLevel>()))
            .saturating_add(asks.capacity().saturating_mul(size_of::<ExactBookLevel>()))
    }

    pub(crate) fn snapshot_update_id(&self) -> Option<u64> {
        match self {
            Self::Snapshot(value) => Some(value.last_update_id),
            Self::Delta(_) => None,
        }
    }

    pub(crate) fn final_update_id(&self) -> Option<u64> {
        match self {
            Self::Delta(value) => Some(value.final_update_id),
            Self::Snapshot(_) => None,
        }
    }

    pub(crate) fn update_provenance(&mut self, source_revision: u64, source_fingerprint: u64) {
        let identity = match self {
            Self::Snapshot(value) => &mut value.identity,
            Self::Delta(value) => &mut value.identity,
        };
        identity.source_revision = source_revision;
        identity.source_fingerprint = source_fingerprint;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiTransportPolicy {
    pub connect_timeout: Duration,
    pub establishment_timeout: Duration,
    pub request_timeout: Duration,
    pub established_read_timeout: Duration,
    pub max_response_bytes: usize,
}

impl Default for RpiTransportPolicy {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_millis(250),
            establishment_timeout: Duration::from_millis(750),
            request_timeout: Duration::from_millis(750),
            established_read_timeout: Duration::from_secs(1),
            max_response_bytes: MAX_RPI_REST_BODY_BYTES,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RpiGenerationAddresses {
    addresses: Arc<[SocketAddr]>,
}

impl RpiGenerationAddresses {
    pub fn new(mut addresses: Vec<SocketAddr>) -> Result<Self, RpiDepthError> {
        addresses.sort_unstable();
        let original_len = addresses.len();
        addresses.dedup();
        if addresses.is_empty() || addresses.len() != original_len {
            return Err(RpiDepthError::new(
                RpiDepthErrorCode::InvalidProviderValue,
                "resolver must return unique addresses",
            ));
        }
        Ok(Self {
            addresses: addresses.into(),
        })
    }

    #[must_use]
    pub fn all(&self) -> &[SocketAddr] {
        &self.addresses
    }

    #[must_use]
    pub fn select(&self, generation: u64) -> Option<SocketAddr> {
        select_generation_address(&self.addresses, generation)
    }

    #[must_use]
    pub fn select_if_active(&self, generation: u64, cancelled: &AtomicBool) -> Option<SocketAddr> {
        (!cancelled.load(Ordering::Acquire))
            .then(|| self.select(generation))
            .flatten()
    }
}

#[must_use]
pub fn select_generation_address(addresses: &[SocketAddr], generation: u64) -> Option<SocketAddr> {
    (!addresses.is_empty()).then(|| addresses[generation as usize % addresses.len()])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiRestRequestKind {
    ExchangeInfo,
    Snapshot,
}

impl RpiRestRequestKind {
    #[must_use]
    pub const fn weight(self) -> u64 {
        match self {
            Self::ExchangeInfo => 1,
            Self::Snapshot => 20,
        }
    }
}

#[derive(Debug, Default)]
pub struct RpiRequestTelemetry {
    requests: AtomicU64,
    weight: AtomicU64,
}

impl RpiRequestTelemetry {
    pub(crate) fn record(&self, kind: RpiRestRequestKind) {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.weight.fetch_add(kind.weight(), Ordering::Relaxed);
    }

    #[must_use]
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn weight(&self) -> u64 {
        self.weight.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct RpiDepthConfig {
    pub identity: RpiDepthIdentity,
    pub websocket_endpoint: String,
    pub exchange_info_endpoint: String,
    pub snapshot_endpoint: String,
    pub channel_capacity: usize,
    pub reconnect_limit: u32,
    pub reconnect_backoff: Duration,
    pub generation_floor: u64,
    pub transport: RpiTransportPolicy,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RpiDepthStatus {
    pub generation: u64,
    pub received: u64,
    pub drops: u64,
    pub recoveries: u64,
    pub last_error: Option<Arc<str>>,
}
