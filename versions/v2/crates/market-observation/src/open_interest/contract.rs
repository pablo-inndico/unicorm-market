use v2_runtime_core::BaseQuantity;

use crate::{
    LimitationCode, LimitationSet, MetricIdentity, MetricSnapshot, ObservationAvailability,
    ObservationFamily, ProviderSampleIdentity,
};

pub const OPEN_INTEREST_SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// Historical Binance aggregation period admitted by Slice D.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoricalOpenInterestPeriod {
    FiveMinutes,
}

impl HistoricalOpenInterestPeriod {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::FiveMinutes => 1,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, crate::IdentityError> {
        match code {
            1 => Ok(Self::FiveMinutes),
            _ => Err(crate::IdentityError::UnknownCode),
        }
    }
}

/// Provider-defined value whose currency/unit is intentionally not inferred.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderReportedValueUnit {
    Unspecified,
}

impl ProviderReportedValueUnit {
    #[must_use]
    pub const fn code(self) -> u8 {
        1
    }
}

/// Pure reducer policy derived from the complete applied Settings snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestPolicy {
    pub freshness_us: u64,
    pub max_join_skew_us: u64,
    pub metric_window_us: u64,
}

/// Current provider value published without historical substitution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurrentOpenInterestView {
    pub identity: ProviderSampleIdentity,
    pub open_interest_base: BaseQuantity,
    pub requested_cadence_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub rate_limited: bool,
    pub limitations: LimitationSet,
}

/// Frozen current-poller telemetry projected without owning its lifecycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurrentOpenInterestQuality {
    pub samples: u64,
    pub drops: u64,
    pub rate_limits: u64,
    pub failures: u64,
    pub last_sample_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub backoff_us: u64,
    pub queue_capacity: usize,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub availability: ObservationAvailability,
    pub limitations: LimitationSet,
}

/// Bounded request-latency distribution persisted as operational metadata.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OpenInterestLatencyQuality {
    pub current_us: Option<u64>,
    pub count: usize,
    pub p50_us: Option<u64>,
    pub p95_us: Option<u64>,
    pub p99_us: Option<u64>,
    pub max_us: Option<u64>,
    pub rejected_samples: u64,
}

/// Source health persisted separately from current or historical OI values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestSourceQuality {
    pub family: ObservationFamily,
    pub identity: ProviderSampleIdentity,
    pub samples: u64,
    pub requests: u64,
    pub rate_limits: u64,
    pub failures: u64,
    pub queue_capacity: usize,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub dropped_outputs: u64,
    pub backoff_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub request_latency: OpenInterestLatencyQuality,
    pub availability: ObservationAvailability,
    pub limitations: LimitationSet,
}

impl OpenInterestSourceQuality {
    #[must_use]
    pub fn is_semantically_valid(self) -> bool {
        super::quality::is_semantically_valid(self)
    }
}

impl CurrentOpenInterestQuality {
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            samples: 0,
            drops: 0,
            rate_limits: 0,
            failures: 0,
            last_sample_us: 0,
            observed_cadence_us: None,
            backoff_us: 0,
            queue_capacity: 0,
            queue_depth: 0,
            queue_high_water: 0,
            availability: ObservationAvailability::Unavailable,
            limitations: LimitationSet::from_bits(0),
        }
    }
}

/// Exact causal inputs behind one OI metric value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestMetricInputs {
    pub current: ProviderSampleIdentity,
    pub previous: Option<ProviderSampleIdentity>,
    pub mark: Option<ProviderSampleIdentity>,
}

/// Dataset-only history health; historical market values are intentionally absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoricalRecorderState {
    RecordingDisabled,
    BaseCaptureUnavailable,
    RecorderStartFailed,
    RecorderUnavailable,
    RecorderSaturated,
    Ready,
}

/// Dataset-only history health; historical market values are intentionally absent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HistoricalOpenInterestDatasetStatus {
    pub enabled: bool,
    pub source_generation: u64,
    pub received_rows: u64,
    pub persisted_rows: u64,
    pub lost_rows: u64,
    pub late_rows: u64,
    pub requests: u64,
    pub rate_limits: u64,
    pub source_dropped_rows: u64,
    pub source_queue_depth: usize,
    pub source_queue_high_water: usize,
    pub backoff_us: u64,
    pub last_receive_time_us: u64,
    pub age_us: u64,
    pub observed_cadence_us: Option<u64>,
    pub duplicate_rows: u64,
    pub changed_tuple_rows: u64,
    pub temporal_regression_rows: u64,
    pub settings_mismatch_rows: u64,
    pub recorder_state: HistoricalRecorderState,
    pub source_availability: ObservationAvailability,
    pub source_limitations: LimitationSet,
    pub availability: ObservationAvailability,
    pub limitations: LimitationSet,
}

pub(super) fn same_source_context(
    left: ProviderSampleIdentity,
    right: ProviderSampleIdentity,
) -> bool {
    left.source.venue == right.source.venue
        && left.source.market_family == right.source.market_family
        && left.source.pair == right.source.pair
        && left.source.settings_revision == right.source.settings_revision
        && left.source.settings_fingerprint == right.source.settings_fingerprint
}

pub(super) fn unavailable_metric(
    identity: MetricIdentity,
    availability: ObservationAvailability,
    limitations: impl IntoIterator<Item = LimitationCode>,
) -> MetricSnapshot {
    MetricSnapshot {
        identity,
        value: None,
        observed_at_us: 0,
        availability,
        limitations: LimitationSet::from_codes(limitations),
    }
}

/// Immutable OI-owned online state; historical values are deliberately absent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenInterestObservationSnapshot {
    pub schema_version: u32,
    pub current: Option<CurrentOpenInterestView>,
    pub current_quality: CurrentOpenInterestQuality,
    pub relative_change: MetricSnapshot,
    pub relative_inputs: Option<OpenInterestMetricInputs>,
    pub marked_quote_amount: MetricSnapshot,
    pub marked_inputs: Option<OpenInterestMetricInputs>,
    pub history: HistoricalOpenInterestDatasetStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenInterestApplyOutcome {
    Applied,
    ResetGeneration,
    RejectedIdentity,
    RejectedOrder,
    RejectedGeneration,
    RejectedValue,
    Ignored,
}
