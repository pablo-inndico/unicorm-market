/// Version of the point-in-time evidence read model.
pub const EVIDENCE_SCHEMA_VERSION: u32 = 1;

use crate::{
    BaseQuantity, INTERNAL_MEASUREMENT_SCHEMA_VERSION, MeasurementUnit, PriceQuotePerBase, Ratio,
    UnixMicros,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceVenue {
    FuturesPerpetual,
    Spot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AggressorSide {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceAuthority {
    Authoritative,
    Warming,
    Partial,
    Stale,
    Disagreement,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceLifecycle {
    Proposed,
    Collected,
    QualityVerified,
    ValidatedForResearch,
    RejectedRedundant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceFamily {
    ExecutedFlow,
    LiquidityDynamics,
    DerivativesPressure,
    ForcedFlow,
    SpotPerpetual,
    VolatilityActivity,
}

/// Immutable calculator policy persisted beside evidence so offline replay can
/// rebuild the exact bounded stage without loading mutable runtime settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceReplayPolicy {
    pub market_pair: String,
    pub evidence_set_version: String,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub window_us: u64,
    pub futures_freshness_us: u64,
    pub spot_freshness_us: u64,
    pub interest_freshness_us: u64,
    pub liquidation_freshness_us: u64,
    pub max_cross_source_skew_us: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceIdentity {
    pub venue: SourceVenue,
    pub instrument: String,
    pub sequence: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl SourceIdentity {
    #[must_use]
    pub fn receive_lag_us(&self) -> u64 {
        self.receive_time_us.saturating_sub(self.event_time_us)
    }

    #[must_use]
    pub fn age_at(&self, now_us: u64) -> u64 {
        now_us.saturating_sub(self.receive_time_us)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AggressorTradeEvent {
    pub source: SourceIdentity,
    pub side: AggressorSide,
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
}

impl AggressorTradeEvent {
    #[must_use]
    pub fn quote_notional(&self) -> f64 {
        self.price * self.quantity
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReferencePriceEvent {
    pub source: SourceIdentity,
    pub mark_price: PriceQuotePerBase,
    pub index_price: Option<PriceQuotePerBase>,
    pub estimated_settle_price: Option<PriceQuotePerBase>,
    pub funding_rate: Option<Ratio>,
    pub next_funding_time_us: Option<UnixMicros>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenInterestSample {
    pub source: SourceIdentity,
    pub open_interest_base: BaseQuantity,
    pub requested_cadence_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub rate_limited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiquidationEvent {
    pub source: SourceIdentity,
    pub side: AggressorSide,
    pub price: PriceQuotePerBase,
    pub original_quantity: BaseQuantity,
    pub filled_quantity: BaseQuantity,
    pub partial_coverage: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpotTradeEvent {
    pub source: SourceIdentity,
    pub side: AggressorSide,
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpotBookEvent {
    pub source: SourceIdentity,
    pub best_bid: PriceQuotePerBase,
    pub bid_quantity: BaseQuantity,
    pub best_ask: PriceQuotePerBase,
    pub ask_quantity: BaseQuantity,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceMetric {
    pub name: String,
    pub value: Option<f64>,
    pub unit: MeasurementUnit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceFamilySnapshot {
    pub family: EvidenceFamily,
    pub lifecycle: EvidenceLifecycle,
    pub authority: EvidenceAuthority,
    pub source: String,
    pub event_time_us: u64,
    pub receive_time_us: u64,
    pub freshness_us: u64,
    pub coverage_bps: u64,
    pub limitation: String,
    pub definition_version: String,
    pub quality: crate::EvidenceQuality,
    pub metrics: Vec<EvidenceMetric>,
}

impl EvidenceFamilySnapshot {
    #[must_use]
    pub fn metric(&self, name: &str) -> Option<&EvidenceMetric> {
        self.metrics.iter().find(|metric| metric.name == name)
    }

    #[must_use]
    pub fn unavailable(family: EvidenceFamily, limitation: impl Into<String>) -> Self {
        Self {
            family,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority: EvidenceAuthority::Unavailable,
            source: "unavailable".to_owned(),
            event_time_us: 0,
            receive_time_us: 0,
            freshness_us: 0,
            coverage_bps: 0,
            limitation: limitation.into(),
            definition_version: "evidence-v1".to_owned(),
            quality: crate::EvidenceQuality::default(),
            metrics: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceSnapshot {
    pub schema_version: u32,
    pub measurement_schema_version: u32,
    pub evidence_set_version: String,
    pub revision: u64,
    pub generated_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub executed_flow: EvidenceFamilySnapshot,
    pub liquidity: EvidenceFamilySnapshot,
    pub derivatives: EvidenceFamilySnapshot,
    pub forced_flow: EvidenceFamilySnapshot,
    pub spot_perpetual: EvidenceFamilySnapshot,
    pub volatility_activity: EvidenceFamilySnapshot,
}

impl EvidenceSnapshot {
    #[must_use]
    pub fn unavailable() -> Self {
        Self {
            schema_version: EVIDENCE_SCHEMA_VERSION,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            evidence_set_version: "institutional-public-v1".to_owned(),
            revision: 0,
            generated_at_us: 0,
            source_revision: 0,
            source_fingerprint: 0,
            executed_flow: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::ExecutedFlow,
                "no data",
            ),
            liquidity: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::LiquidityDynamics,
                "no data",
            ),
            derivatives: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::DerivativesPressure,
                "no data",
            ),
            forced_flow: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::ForcedFlow,
                "partial public stream unavailable",
            ),
            spot_perpetual: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::SpotPerpetual,
                "no aligned sources",
            ),
            volatility_activity: EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::VolatilityActivity,
                "context unavailable",
            ),
        }
    }
}
