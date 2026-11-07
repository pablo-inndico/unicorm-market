//! Actual OI state only; history values remain checkpoint context, not facts.
use super::*;
use v2_market_observation::*;

impl Wire for HistoricalRecorderState {
    const MAX_BYTES: usize = 1;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let code = match self {
            Self::RecordingDisabled => 1u8,
            Self::BaseCaptureUnavailable => 2,
            Self::RecorderStartFailed => 3,
            Self::RecorderUnavailable => 4,
            Self::RecorderSaturated => 5,
            Self::Ready => 6,
        };
        code.put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        match u8::get(input)? {
            1 => Ok(Self::RecordingDisabled),
            2 => Ok(Self::BaseCaptureUnavailable),
            3 => Ok(Self::RecorderStartFailed),
            4 => Ok(Self::RecorderUnavailable),
            5 => Ok(Self::RecorderSaturated),
            6 => Ok(Self::Ready),
            _ => Err(CodecError::Invalid("schema1 recorder state")),
        }
    }
}

record!(OpenInterestPolicy {
    freshness_us: u64,
    max_join_skew_us: u64,
    metric_window_us: u64,
});

record!(CurrentOpenInterestView {
    identity: ProviderSampleIdentity,
    open_interest_base: f64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    rate_limited: bool,
    limitations: LimitationSet,
});

record!(CurrentOpenInterestQuality {
    samples: u64,
    drops: u64,
    rate_limits: u64,
    failures: u64,
    last_sample_us: u64,
    observed_cadence_us: Option<u64>,
    backoff_us: u64,
    queue_capacity: usize,
    queue_depth: usize,
    queue_high_water: usize,
    availability: ObservationAvailability,
    limitations: LimitationSet,
});

record!(OpenInterestMetricInputs {
    current: ProviderSampleIdentity,
    previous: Option<ProviderSampleIdentity>,
    mark: Option<ProviderSampleIdentity>,
});

record!(HistoricalOpenInterestDatasetStatus {
    enabled: bool,
    source_generation: u64,
    received_rows: u64,
    persisted_rows: u64,
    lost_rows: u64,
    late_rows: u64,
    requests: u64,
    rate_limits: u64,
    source_dropped_rows: u64,
    source_queue_depth: usize,
    source_queue_high_water: usize,
    backoff_us: u64,
    last_receive_time_us: u64,
    age_us: u64,
    observed_cadence_us: Option<u64>,
    duplicate_rows: u64,
    changed_tuple_rows: u64,
    temporal_regression_rows: u64,
    settings_mismatch_rows: u64,
    recorder_state: HistoricalRecorderState,
    source_availability: ObservationAvailability,
    source_limitations: LimitationSet,
    availability: ObservationAvailability,
    limitations: LimitationSet,
});

record!(OpenInterestObservationSnapshot {
    schema_version: u32,
    current: Option<CurrentOpenInterestView>,
    current_quality: CurrentOpenInterestQuality,
    relative_change: MetricSnapshot,
    relative_inputs: Option<OpenInterestMetricInputs>,
    marked_quote_amount: MetricSnapshot,
    marked_inputs: Option<OpenInterestMetricInputs>,
    history: HistoricalOpenInterestDatasetStatus,
});

record!(OpenInterestContinuationState {
    schema_version: u32,
    settings_revision: u64,
    settings_fingerprint: u64,
    policy: OpenInterestPolicy,
    current: Option<CurrentOpenInterestView>,
    selected_mark: Option<(ProviderSampleIdentity, f64)>,
    snapshot: OpenInterestObservationSnapshot,
});
