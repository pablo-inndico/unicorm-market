use std::time::Duration;

use v2_runtime_core::LatencyDistribution;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenInterestConfig {
    pub symbol: String,
    pub endpoint: String,
    pub cadence: Duration,
    pub maximum_backoff: Duration,
    pub channel_capacity: usize,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl OpenInterestConfig {
    #[must_use]
    pub fn btcusdt() -> Self {
        Self {
            symbol: "BTCUSDT".to_owned(),
            endpoint: "https://fapi.binance.com/fapi/v1/openInterest".to_owned(),
            cadence: Duration::from_secs(5),
            maximum_backoff: Duration::from_secs(60),
            channel_capacity: 16,
            source_revision: 0,
            source_fingerprint: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenInterestStatus {
    pub samples: u64,
    pub drops: u64,
    pub rate_limits: u64,
    pub failures: u64,
    pub last_sample_us: u64,
    pub last_observed_cadence_us: Option<u64>,
    pub backoff_us: u64,
    pub unavailable_reason: Option<String>,
    pub channel_capacity: usize,
    pub channel_depth: usize,
    pub channel_high_water: usize,
    pub request_latency: LatencyDistribution,
}
