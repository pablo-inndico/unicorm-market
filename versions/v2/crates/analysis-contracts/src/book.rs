//! Analytical metric values; missing is never a fabricated zero.
use crate::AdmittedBook;
use v2_runtime_core::{BasisPoints, PriceQuotePerBase};
use v2_runtime_core::{InstrumentGrid, SharedSettingsSnapshot};

/// Source-specific reason for an absent reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookReason {
    UnsupportedRegion,
    EmptyRegion,
    NoInteriorPair,
    Warming,
    UnknownInterval,
    TrackingCapacity,
    Censored,
    NoEpisode,
}

/// One reading in its parent's formula/unit/region/lineage contract.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading<T> {
    Value(T),
    Unavailable(BookReason),
}
impl<T: Copy> Reading<T> {
    pub fn value(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Unavailable(_) => None,
        }
    }
}

/// Complete retained settings authority plus actual selected publication clocks.
#[derive(Clone, Debug, PartialEq)]
pub struct BookIdentity {
    pub settings: SharedSettingsSnapshot,
    pub route: String,
    pub instrument: String,
    pub source_generation: u64,
    pub sequence: u64,
    pub publication_revision: u64,
    pub event_at_us: u64,
    pub received_at_us: u64,
    pub published_at_us: u64,
    pub assessed_at_us: u64,
    pub grid: InstrumentGrid,
    pub checksum: u64,
}
impl BookIdentity {
    pub fn from_frame(frame: &AdmittedBook<'_>) -> Self {
        let m = frame.market();
        let i = frame.publication();
        Self {
            settings: frame.settings().clone(),
            route: i.route.clone(),
            instrument: m.symbol.clone(),
            source_generation: m.source_generation,
            sequence: m.last_update_id,
            publication_revision: i.revision,
            event_at_us: m.last_exchange_time_us,
            received_at_us: m.last_receive_time_us,
            published_at_us: i.published_at_us,
            assessed_at_us: frame.as_of_us(),
            grid: m.grid,
            checksum: m.checksum,
        }
    }
}

/// Marginal (lower,upper] and cumulative quote amounts, not base quantities.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthBand {
    pub lower_bps: BasisPoints,
    pub upper_bps: BasisPoints,
    pub depth: Reading<v2_runtime_core::QuoteAmount>,
    pub cumulative_depth: Reading<v2_runtime_core::QuoteAmount>,
    pub structure: crate::BandStructure,
}

/// Profile v1: one immutable analytical result shared by later calculators.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthProfile {
    pub schema_version: u16,
    pub formula_version: u16,
    pub identity: BookIdentity,
    pub midpoint: PriceQuotePerBase,
    pub bids: Vec<DepthBand>,
    pub asks: Vec<DepthBand>,
}
