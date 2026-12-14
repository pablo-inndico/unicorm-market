//! Immutable F3 read model. Values and operational receipts remain separate.
pub use super::TopTraderPositionFact;
use super::quality::TopTraderPositionQuality;
use crate::{LimitationSet, ObservationAvailability, ObservationHeader};
use v2_runtime_core::UnixMicros;

/// Actual ingress quality used by one final publication, separate from provider data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionPublicationGate {
    pub ingress_generation: u64,
    pub ingress_authoritative: bool,
}

/// The latest assessed receipt; it does not necessarily own current authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionQualityFact {
    pub header: ObservationHeader,
    pub details: TopTraderPositionQuality,
}

/// Version1 runtime-owned state, with ages already evaluated by its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopTraderPositionObservationSnapshot {
    pub schema_version: u16,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub source_generation: u64,
    pub assessed_at_us: UnixMicros,
    pub latest: Option<TopTraderPositionFact>,
    pub quality: Option<TopTraderPositionQualityFact>,
    /// First valid access refusal in application order for this source generation.
    pub access_refusal: Option<TopTraderPositionQualityFact>,
    /// Local terminal-request watermark; native provider sequence remains zero.
    pub request_watermark: u64,
    pub reported_receipts: u64,
    pub distinct_periods: u64,
    pub unknown_lineage_overflows: u64,
    pub provider_age_us: Option<u64>,
    pub receipt_age_us: Option<u64>,
    pub quality_age_us: Option<u64>,
    pub availability: ObservationAvailability,
    pub limitations: LimitationSet,
}
