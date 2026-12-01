//! Fixed quality metadata; none of these values is a market signal or authority token.
use crate::{DataClass, ProviderSampleIdentity};

/// Version of the additive input-currency quality vocabulary.
pub const POINT_CURRENCY_SCHEMA_VERSION: u32 = 3;

/// Producer role reported by a validated runtime boundary.
/// A serialized label alone cannot manufacture that boundary's proof.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PointProducerKind {
    #[default]
    Unbound,
    StreamingMark,
    CurrentOpenInterest,
    CurrentOpenInterestQuality,
}

/// Evidence about the original clock basis, independent of source currency.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PointTimeBasis {
    #[default]
    Unknown,
    Provider,
    ReceiveFallback,
    LocalObservation,
}

/// Currency of a selected input, not its freshness, predictive value or trade authority.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PointCurrencyState {
    #[default]
    NoWitness,
    Current,
    ControlUnavailable,
    EpochChanged,
    AdmissionGap,
    BeforeGapBoundary,
    FutureReceiveTime,
    ForeignScope,
    ContractMismatch,
    Exhausted,
}

/// Portable producer/gap metadata for future recording; never a runtime capability.
/// Runtime binding additionally needs its actual validated producer and ingress identity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PointInputProvenance {
    pub producer: PointProducerKind,
    /// Count of locally observed gaps when bound before the first send attempt.
    pub gap_revision: Option<u64>,
    /// Relevant gap ordinal for this exact source epoch, separate from lifetime telemetry.
    pub scope_gap_revision: Option<u64>,
    pub time_basis: PointTimeBasis,
}

/// Currentness of one selected fact. Unknown counters remain explicit None.
/// IDs and epochs are opaque counts, never durations or internal conversion inputs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PointInputQuality {
    pub input: Option<ProviderSampleIdentity>,
    pub producer: PointProducerKind,
    pub state: PointCurrencyState,
    pub known_epoch: Option<u64>,
    pub admitted_epoch: Option<u64>,
    pub applied_gap_revision: Option<u64>,
    pub current_gap_revision: Option<u64>,
    pub applied_scope_gap_revision: Option<u64>,
    pub current_scope_gap_revision: Option<u64>,
    /// Actual lost-input receive boundary; never a substituted provider event time.
    pub gap_receive_time_us: Option<v2_runtime_core::UnixMicros>,
    /// Local detection cut used when the loss's receive clock was unreported or invalid.
    pub unclocked_gap_detection_us: Option<v2_runtime_core::UnixMicros>,
    pub time_basis: PointTimeBasis,
}

/// Operational input qualification copied alongside provider facts and metrics.
/// Currency Current does not imply a native timestamp or a fresh/ready metric.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PointCurrencyQualitySnapshot {
    pub schema_version: u32,
    pub data_class: DataClass,
    pub mark: PointInputQuality,
    pub index: PointInputQuality,
    pub oi_current: PointInputQuality,
    pub oi_previous: PointInputQuality,
    /// Exact mark selected by the OI valuation, independently from Reference.mark.
    pub oi_mark: PointInputQuality,
}

impl Default for PointCurrencyQualitySnapshot {
    fn default() -> Self {
        Self {
            schema_version: POINT_CURRENCY_SCHEMA_VERSION,
            data_class: DataClass::QualityMetadata,
            mark: PointInputQuality::default(),
            index: PointInputQuality::default(),
            oi_current: PointInputQuality::default(),
            oi_previous: PointInputQuality::default(),
            oi_mark: PointInputQuality::default(),
        }
    }
}

#[cfg(test)]
#[path = "point_currency_spec.rs"]
mod spec;
