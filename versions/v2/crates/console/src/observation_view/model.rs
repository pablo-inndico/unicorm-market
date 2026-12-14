use v2_market_observation::{
    FormulaId, IdentityProvenance, LimitationCode, MarketFamily, MetricId, ObservationFamily,
    SampledSourceReason, SampledSourceState, SourceRoute, TradeSide, VenueId,
};
use v2_runtime_core::MeasurementUnit;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ObservationViewSnapshot {
    pub(super) top_account: Option<super::top_account::TopAccountView>,
    pub(super) top_position: Option<super::top_position::TopPositionView>,
    pub(crate) schema_version: u32,
    pub(crate) settings_revision: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) published_at_us: u64,
    pub(crate) families: Vec<ObservationFamilyRow>,
    pub(crate) sources: Vec<ObservationSourceRow>,
    pub(crate) coverage: Vec<ObservationCoverageRow>,
    pub(crate) metrics: Vec<ObservationMetricRow>,
    pub(super) liquidation: Option<super::liquidation::LiquidationView>,
    pub(super) global_account: Option<super::positioning::GlobalAccountView>,
    pub(super) global_account_change: Option<super::positioning_change::ChangeView>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationFamilyRow {
    pub(crate) family: ObservationFamily,
    pub(crate) generation: u64,
    pub(crate) last_sequence: u64,
    pub(crate) observed: u64,
    pub(crate) lost: u64,
    pub(crate) last_receive_time_us: u64,
    pub(crate) availability: &'static str,
    pub(crate) queue_capacity: usize,
    pub(crate) queue_depth: usize,
    pub(crate) queue_high_water: usize,
    pub(crate) loss_boundaries: usize,
    pub(crate) lineage_overflow: u64,
    pub(crate) coalesced: u64,
    pub(crate) freshness_us: u64,
    pub(crate) observed_cadence_us: u64,
    pub(crate) recoveries: u64,
    pub(crate) queue_age_us: u64,
    pub(crate) queue_age_max_us: u64,
    pub(crate) processing_latency_us: u64,
    pub(crate) processing_latency_max_us: u64,
    pub(crate) fair_service_turns: u64,
    pub(crate) recorder_queue_capacity: usize,
    pub(crate) recorder_queue_depth: usize,
    pub(crate) recorder_queue_high_water: usize,
    pub(crate) recorder_drops: u64,
    pub(crate) recorder_segments: u64,
    pub(crate) recorder_records: u64,
    pub(crate) recorder_available: bool,
    pub(crate) limitations: Vec<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationSourceRow {
    pub(crate) family: ObservationFamily,
    pub(crate) venue: VenueId,
    pub(crate) market_family: MarketFamily,
    pub(crate) pair: String,
    pub(crate) route: SourceRoute,
    pub(crate) provenance: IdentityProvenance,
    pub(crate) source_generation: u64,
    pub(crate) settings_revision: u64,
    pub(crate) settings_fingerprint: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObservationCoverageRow {
    pub(crate) family: ObservationFamily,
    pub(crate) retained: usize,
    pub(crate) complete: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ObservationMetricRow {
    pub(crate) metric: MetricId,
    pub(crate) formula: FormulaId,
    pub(crate) unit: MeasurementUnit,
    pub(crate) window_us: u64,
    pub(crate) value_bits: Option<u64>,
    pub(crate) observed_at_us: u64,
    pub(crate) age_us: u64,
    pub(crate) availability: &'static str,
    pub(crate) limitations: Vec<u16>,
}

impl ObservationMetricRow {
    pub(crate) fn value(&self) -> Option<f64> {
        self.value_bits.map(f64::from_bits)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReferenceDirectKind {
    SpotTrade,
    PerpetualTrade,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReferenceProviderKind {
    MarkPrice,
    IndexPrice,
    EstimatedSettlement,
    CurrentFunding,
    FundingPolicy,
    ProviderBasis,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ReferenceIdentityRow {
    pub(super) venue: VenueId,
    pub(super) market_family: MarketFamily,
    pub(super) pair: String,
    pub(super) route: SourceRoute,
    pub(super) provenance: IdentityProvenance,
    pub(super) generation: u64,
    pub(super) sequence: u64,
    pub(super) event_time_us: u64,
    pub(super) receive_time_us: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReferenceDirectRow {
    pub(super) kind: ReferenceDirectKind,
    pub(super) price_bits: Option<u64>,
    pub(super) quantity_bits: Option<u64>,
    pub(super) side: Option<TradeSide>,
    pub(super) age_us: u64,
    pub(super) cadence_us: u64,
    pub(super) availability: &'static str,
    pub(super) coverage: Option<(usize, usize)>,
    pub(super) limitations: Vec<LimitationCode>,
    pub(super) identity: Option<ReferenceIdentityRow>,
}

impl ReferenceDirectRow {
    pub(super) fn price(&self) -> Option<f64> {
        self.price_bits.map(f64::from_bits)
    }

    pub(super) fn quantity(&self) -> Option<f64> {
        self.quantity_bits.map(f64::from_bits)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReferenceProviderRow {
    pub(super) kind: ReferenceProviderKind,
    pub(super) values: [Option<u64>; 5],
    pub(super) aux: [u64; 2],
    pub(super) age_us: u64,
    pub(super) cadence_us: u64,
    pub(super) availability: &'static str,
    pub(super) coverage: Option<(usize, usize)>,
    pub(super) limitations: Vec<LimitationCode>,
    pub(super) identity: Option<ReferenceIdentityRow>,
}

impl ReferenceProviderRow {
    pub(super) fn value(&self, index: usize) -> Option<f64> {
        self.values[index].map(f64::from_bits)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReferenceMetricRow {
    pub(super) metric: MetricId,
    pub(super) formula: FormulaId,
    pub(super) unit: MeasurementUnit,
    pub(super) window_us: u64,
    pub(super) value_bits: Option<u64>,
    pub(super) observed_at_us: u64,
    pub(super) age_us: u64,
    pub(super) availability: &'static str,
    pub(super) limitations: Vec<LimitationCode>,
}

impl ReferenceMetricRow {
    pub(super) fn value(&self) -> Option<f64> {
        self.value_bits.map(f64::from_bits)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ReferenceQualityRow {
    pub(super) family: ObservationFamily,
    pub(super) state: Option<SampledSourceState>,
    pub(super) reason: Option<SampledSourceReason>,
    pub(super) requests: u64,
    pub(super) provider_weight: u64,
    pub(super) rate_limits: u64,
    pub(super) queue_depth: usize,
    pub(super) queue_high_water: usize,
    pub(super) dropped_outputs: u64,
    pub(super) backoff_us: u64,
    pub(super) age_us: u64,
    pub(super) limitations: Vec<LimitationCode>,
    pub(super) identity: Option<ReferenceIdentityRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReferenceView {
    pub(super) schema_version: u16,
    pub(super) settings_revision: u64,
    pub(super) settings_fingerprint: u64,
    pub(super) published_at_us: u64,
    pub(super) direct: Vec<ReferenceDirectRow>,
    pub(super) provider: Vec<ReferenceProviderRow>,
    pub(super) metrics: Vec<ReferenceMetricRow>,
    pub(super) quality: Vec<ReferenceQualityRow>,
}
