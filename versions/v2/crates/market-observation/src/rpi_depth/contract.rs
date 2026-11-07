use std::{mem::size_of, sync::Arc};

use v2_runtime_core::{ExactBookLevel, InstrumentGrid};

use crate::{LimitationSet, MarketFamily, PairIdentity, SourceIdentity};

/// Provider endpoint that established an RPI generation's exact price/size grid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthGridEndpoint {
    /// Binance USD-M `GET /fapi/v1/exchangeInfo`.
    BinanceUsdMExchangeInfo,
}

impl RpiDepthGridEndpoint {
    /// Stable persistence code for the closed endpoint vocabulary.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::BinanceUsdMExchangeInfo => 1,
        }
    }

    /// Decodes a stable endpoint code and rejects unknown future values.
    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::BinanceUsdMExchangeInfo),
            _ => None,
        }
    }
}

/// Exact provider filter field used to construct one grid dimension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthGridFilter {
    /// The provider's authoritative price-increment filter supplied the grid.
    PriceFilterTickSize,
    /// The provider's authoritative quantity-increment filter supplied the grid.
    LotSizeStepSize,
}

impl RpiDepthGridFilter {
    /// Stable persistence code for the closed filter vocabulary.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::PriceFilterTickSize => 1,
            Self::LotSizeStepSize => 2,
        }
    }

    /// Decodes a stable filter code and rejects unknown future values.
    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::PriceFilterTickSize),
            2 => Some(Self::LotSizeStepSize),
            _ => None,
        }
    }
}

/// Immutable provenance of the exact grid fetched for one RPI source generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthGridProvenance {
    pub endpoint: RpiDepthGridEndpoint,
    pub market_family: MarketFamily,
    pub symbol: PairIdentity,
    pub price_filter: RpiDepthGridFilter,
    pub quantity_filter: RpiDepthGridFilter,
    pub metadata_fetch_time_us: u64,
    pub source_generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthSnapshot {
    pub identity: SourceIdentity,
    pub last_update_id: u64,
    pub event_time_us: u64,
    pub transaction_time_us: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub apply_ordinal: u64,
    pub grid: InstrumentGrid,
    pub grid_provenance: Option<RpiDepthGridProvenance>,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
    pub provider_hides_crossed_levels: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthDelta {
    pub identity: SourceIdentity,
    pub event_time_us: u64,
    pub transaction_time_us: u64,
    pub first_update_id: u64,
    pub final_update_id: u64,
    pub previous_final_update_id: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub apply_ordinal: u64,
    pub grid: InstrumentGrid,
    pub grid_provenance: Option<RpiDepthGridProvenance>,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RpiDepthObservation {
    Snapshot(RpiDepthSnapshot),
    Delta(RpiDepthDelta),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthBookSnapshot {
    pub identity: SourceIdentity,
    pub snapshot_update_id: u64,
    pub last_update_id: u64,
    pub apply_ordinal: u64,
    pub event_time_us: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
    pub grid: InstrumentGrid,
    pub bids: Arc<[ExactBookLevel]>,
    pub asks: Arc<[ExactBookLevel]>,
    pub retained_bid_levels: usize,
    pub retained_ask_levels: usize,
    pub checksum: u64,
    pub provider_hides_crossed_levels: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthAvailability {
    Warming,
    Ready,
    Stale,
    Recovering,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthQualitySnapshot {
    pub availability: RpiDepthAvailability,
    pub source_generation: u64,
    pub freshness_age_us: Option<u64>,
    pub continuous: bool,
    pub retained_bid_levels: usize,
    pub retained_ask_levels: usize,
    pub bid_depth_coverage_bps: u16,
    pub ask_depth_coverage_bps: u16,
    pub join_skew_us: Option<u64>,
    pub join_ready: bool,
    pub recovery_count: u64,
    pub limitations: LimitationSet,
}

impl RpiDepthObservation {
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

    #[must_use]
    pub const fn identity(&self) -> SourceIdentity {
        match self {
            Self::Snapshot(value) => value.identity,
            Self::Delta(value) => value.identity,
        }
    }

    #[must_use]
    pub const fn apply_ordinal(&self) -> u64 {
        match self {
            Self::Snapshot(value) => value.apply_ordinal,
            Self::Delta(value) => value.apply_ordinal,
        }
    }

    /// Exact grid and its provider provenance for this source generation.
    #[must_use]
    pub const fn grid_metadata(&self) -> Option<(InstrumentGrid, RpiDepthGridProvenance)> {
        match self {
            Self::Snapshot(value) => match value.grid_provenance {
                Some(provenance) => Some((value.grid, provenance)),
                None => None,
            },
            Self::Delta(value) => match value.grid_provenance {
                Some(provenance) => Some((value.grid, provenance)),
                None => None,
            },
        }
    }
}
