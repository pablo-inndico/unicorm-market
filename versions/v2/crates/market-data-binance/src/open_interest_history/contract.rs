use v2_runtime_core::BaseQuantity;

/// Provider-reported historical OI value whose currency/unit is not guaranteed.
pub type ProviderReportedOpenInterestValue = f64;

/// Complete request identity for one historical open-interest page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoricalOpenInterestRequest {
    pub symbol: String,
    pub period: String,
    pub limit: u16,
    pub future_tolerance_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// One provider period retained only for dataset/backfill use.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalOpenInterestRow {
    pub symbol: String,
    pub period: String,
    pub open_interest_compatibility_base: BaseQuantity,
    pub provider_reported_value: ProviderReportedOpenInterestValue,
    pub period_end_us: u64,
    pub request_started_us: u64,
    pub received_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// One bounded provider response; the queue stores batches rather than rows.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalOpenInterestBatch {
    pub rows: Box<[HistoricalOpenInterestRow]>,
    pub request_started_us: u64,
    pub received_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
    pub charged_bytes: usize,
}
