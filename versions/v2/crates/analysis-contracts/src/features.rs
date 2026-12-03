//! Predictor-facing selection contract. Selection never grants predictive admission.
use crate::{BookAnalysisSnapshot, BookReason};
use std::sync::Arc;
use v2_runtime_core::{
    BasisPoints, DurationMicros, MarketSourceState, MeasurementUnit, PriceQuotePerBase, PriceTicks,
    SharedSettingsSnapshot, UnixMicros,
};
/// Scalar accompanied by a CLOSED canonical unit and exact region/window.
pub type FeatureScalar = f64;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookFamily {
    Profile,
    Imbalance,
    Structure,
    Persistence,
    Recovery,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookFeatureKind {
    DepthQuote,
    Imbalance,
    ConcentrationShare,
    GapBps,
    PersistenceOccupancy,
    RecoveryProgress,
}
impl BookFeatureKind {
    pub fn family(self) -> BookFamily {
        match self {
            Self::DepthQuote => BookFamily::Profile,
            Self::Imbalance => BookFamily::Imbalance,
            Self::ConcentrationShare | Self::GapBps => BookFamily::Structure,
            Self::PersistenceOccupancy => BookFamily::Persistence,
            Self::RecoveryProgress => BookFamily::Recovery,
        }
    }
    pub fn unit(self) -> MeasurementUnit {
        match self {
            Self::DepthQuote => MeasurementUnit::QuoteAmount,
            Self::GapBps => MeasurementUnit::BasisPoints,
            _ => MeasurementUnit::Ratio,
        }
    }
}
#[derive(Clone, Debug)]
pub struct BookReadContext {
    pub settings: SharedSettingsSnapshot,
    pub source: MarketSourceState,
    pub route: String,
    pub as_of_us: UnixMicros,
}
#[derive(Clone, Debug)]
pub struct BookFeatureRequest {
    pub schema_version: u16,
    pub formula_version: u16,
    pub feature_set_version: String,
    pub horizon_us: DurationMicros,
    pub max_age_us: DurationMicros,
    pub family: BookFamily,
    pub fields: Vec<BookField>,
}
/// Imbalance has a two-sided scope; other readings require one side.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookFeatureSide {
    Bid,
    Ask,
    Both,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BookField {
    pub kind: BookFeatureKind,
    pub side: BookFeatureSide,
    pub band: usize,
    pub price_ticks: Option<PriceTicks>,
    pub unit: MeasurementUnit,
    pub required: bool,
}
/// Band distances use the current midpoint; recovery uses a frozen reference.
#[derive(Clone, Debug, PartialEq)]
pub enum FeatureRegion {
    DistanceBand {
        lower_bps: BasisPoints,
        upper_bps: BasisPoints,
        midpoint: PriceQuotePerBase,
    },
    FixedBand {
        lower_bps: BasisPoints,
        upper_bps: BasisPoints,
        midpoint: PriceQuotePerBase,
        anchor_sequence: u64,
    },
    AbsolutePrice {
        side: BookFeatureSide,
        price_ticks: PriceTicks,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeatureWindow {
    Point,
    Fast {
        window_us: DurationMicros,
        coverage_bps: u16,
    },
    Episode {
        triggered_at_us: Option<UnixMicros>,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedBookValue {
    pub field: BookField,
    pub value: Option<FeatureScalar>,
    pub missing: Option<BookReason>,
    pub unit: MeasurementUnit,
    pub region: FeatureRegion,
    pub window: FeatureWindow,
}
#[derive(Clone, Debug)]
pub struct SelectedBookFeatures {
    pub publication: Arc<BookAnalysisSnapshot>,
    pub feature_set_version: String,
    pub horizon_us: DurationMicros,
    pub values: Vec<SelectedBookValue>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeatureError {
    UnsupportedVersion,
    InvalidRequest,
    WrongUnit,
    WrongHorizon,
    ForeignSettings,
    SourceMismatch,
    FutureInput,
    Stale,
    Unavailable,
    RequiredMissing(BookReason),
}
/// One in-process publication source. Implementors return the cached Arc only.
/// Callers bound leases; implementations must never wait for a publication.
pub trait AnalysisPublicationPort {
    fn book(&self, context: &BookReadContext) -> Result<Arc<BookAnalysisSnapshot>, FeatureError>;
}
