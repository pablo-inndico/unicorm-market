use v2_runtime_core::UnixMicros;

use crate::{
    LimitationCode, LimitationSet, MetricIdentity, MetricScalar, OBSERVATION_SCHEMA_VERSION,
    ObservationFamily, OpenInterestObservationSnapshot, ReferenceObservationSnapshot,
    SourceIdentity,
};

/// Point-in-time family or metric authority without directional meaning.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationAvailability {
    Warming,
    Authoritative,
    Partial,
    Stale,
    Unavailable,
}

impl ObservationAvailability {
    /// Stable appendix and persistence code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Warming => 1,
            Self::Authoritative => 2,
            Self::Partial => 3,
            Self::Stale => 4,
            Self::Unavailable => 5,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, crate::IdentityError> {
        match code {
            1 => Ok(Self::Warming),
            2 => Ok(Self::Authoritative),
            3 => Ok(Self::Partial),
            4 => Ok(Self::Stale),
            5 => Ok(Self::Unavailable),
            _ => Err(crate::IdentityError::UnknownCode),
        }
    }
}

/// Bounded operational telemetry owned by one observation family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FamilyRuntimeTelemetry {
    pub queue_capacity: usize,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub loss_boundaries: usize,
    pub lineage_overflow: u64,
    pub coalesced: u64,
    pub freshness_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub recoveries: u64,
    pub queue_age_us: u64,
    pub queue_age_max_us: u64,
    pub processing_latency_us: u64,
    pub processing_latency_max_us: u64,
    pub fair_service_turns: u64,
    pub recorder_queue_capacity: usize,
    pub recorder_queue_depth: usize,
    pub recorder_queue_high_water: usize,
    pub recorder_drops: u64,
    pub recorder_segments: u64,
    pub recorder_records: u64,
    pub recorder_available: bool,
}

/// Exact retained-window provider-field coverage for one family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FamilyCoverage {
    pub retained_samples: usize,
    pub complete_samples: usize,
}

/// Independently owned family state exposed to persistence and operators.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FamilySnapshot {
    pub family: ObservationFamily,
    pub last_source: Option<SourceIdentity>,
    pub coverage: Option<FamilyCoverage>,
    pub generation: u64,
    pub last_sequence: u64,
    pub observed: u64,
    pub lost: u64,
    pub last_receive_time_us: UnixMicros,
    pub availability: ObservationAvailability,
    pub limitations: Box<[LimitationCode]>,
    pub telemetry: FamilyRuntimeTelemetry,
}

/// Published state of one derived metric.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetricSnapshot {
    pub identity: MetricIdentity,
    pub value: Option<MetricScalar>,
    pub observed_at_us: UnixMicros,
    pub availability: ObservationAvailability,
    pub limitations: LimitationSet,
}

/// One immutable versioned read model reused by storage and the console.
#[derive(Clone, Debug, PartialEq)]
pub struct ObservationSnapshot {
    /// Actual optional publication decisions; no restored live authority.
    pub publication_qualification: Option<Box<crate::PublicationQualificationSnapshot>>,
    pub public_trades: Option<Box<crate::PublicTradeSnapshot>>,
    pub market_transport: Option<Box<crate::MarketTransportSnapshot>>,
    /// Optional typed input currency; absence is never evidence of healthy inputs.
    pub point_currency: Option<Box<crate::PointCurrencyQualitySnapshot>>,
    /// Optional F3 position population, independently qualified.
    pub top_position: Option<Box<TopTraderPositionPublication>>,
    /// Optional F2 data; absence preserves disabled/legacy publications.
    pub top_account: Option<Box<TopTraderAccountPublication>>,
    pub schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub published_at_us: UnixMicros,
    pub families: Box<[FamilySnapshot]>,
    pub metrics: Box<[MetricSnapshot]>,
    pub reference: Option<ReferenceObservationSnapshot>,
    pub open_interest: Option<OpenInterestObservationSnapshot>,
    pub liquidation: Option<crate::liquidation::LiquidationObservationSnapshot>,
    pub global_account: Option<crate::positioning::snapshot::GlobalAccountObservationSnapshot>,
    /// Qualified F1 change from the same source assessment; absent when disabled.
    pub global_account_change:
        Option<crate::positioning::change_qualification::QualifiedGlobalAccountChangeSnapshot>,
    /// Observed ingress gate from the same publication; absent never means healthy.
    pub global_account_publication_gate:
        Option<crate::positioning::snapshot::GlobalAccountPublicationGate>,
}

impl ObservationSnapshot {
    #[must_use]
    pub fn empty(
        settings_revision: u64,
        settings_fingerprint: u64,
        published_at_us: UnixMicros,
    ) -> Self {
        Self {
            publication_qualification: None,
            public_trades: None,
            market_transport: None,
            point_currency: None,
            schema_version: OBSERVATION_SCHEMA_VERSION,
            settings_revision,
            settings_fingerprint,
            published_at_us,
            families: Box::new([]),
            metrics: Box::new([]),
            reference: None,
            open_interest: None,
            liquidation: None,
            top_account: None,
            top_position: None,
            global_account: None,
            global_account_change: None,
            global_account_publication_gate: None,
        }
    }
}

/// One F2 publication, including actual ingress and separate process-access context.
/// access_origin may belong to older Settings and is not relabeled or replay-proved.
#[derive(Clone, Debug, PartialEq)]
pub struct TopTraderAccountPublication {
 pub raw: crate::positioning::top_account::snapshot::TopTraderAccountObservationSnapshot,
 pub change: crate::positioning::top_account::change_qualification::QualifiedTopTraderAccountChangeSnapshot,
 pub gate: crate::positioning::top_account::snapshot::TopTraderAccountPublicationGate,
 pub access_origin: Option<crate::positioning::top_account::snapshot::TopTraderAccountQualityFact>,
 pub access_blocked: bool,
}

/// One F3 publication, including actual ingress and separate process-access context.
/// access_origin may belong to older Settings and is not relabeled or replay-proved.
#[derive(Clone, Debug, PartialEq)]
pub struct TopTraderPositionPublication {
 pub raw: crate::positioning::top_position::snapshot::TopTraderPositionObservationSnapshot,
 pub change: crate::positioning::top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot,
 pub gate: crate::positioning::top_position::snapshot::TopTraderPositionPublicationGate,
 pub access_origin: Option<crate::positioning::top_position::snapshot::TopTraderPositionQualityFact>,
 pub access_blocked: bool,
}
