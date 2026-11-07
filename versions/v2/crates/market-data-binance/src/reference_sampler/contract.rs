use v2_runtime_core::{PriceQuotePerBase, Ratio};

/// Request projection for Binance funding-policy adjustments.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FundingPolicyRequest {
    pub symbol: String,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// Valid adjustment row reported by Binance for the configured symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct FundingPolicySample {
    pub symbol: String,
    pub adjusted_rate_cap: Ratio,
    pub adjusted_rate_floor: Ratio,
    pub funding_interval_hours: u32,
    pub request_started_us: u64,
    pub received_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// Funding-policy endpoint result without fabricated provider defaults.
#[derive(Clone, Debug, PartialEq)]
pub enum FundingPolicyDisposition {
    Reported(FundingPolicySample),
    NotReported {
        symbol: String,
        request_started_us: u64,
        received_at_us: u64,
        source_revision: u64,
        source_fingerprint: u64,
        sampler_generation: u64,
        request_sequence: u64,
    },
}

/// Request projection for Binance's five-minute perpetual basis aggregate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderBasisRequest {
    pub pair: String,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// One validated provider basis row; it is not an executed trade.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderBasisResponse {
    pub pair: String,
    pub contract_type: String,
    pub period: String,
    pub index_price: PriceQuotePerBase,
    pub futures_price: PriceQuotePerBase,
    pub absolute_basis: PriceQuotePerBase,
    pub basis_rate: Ratio,
    pub annualized_basis_rate: Option<Ratio>,
    pub period_start_us: u64,
    pub request_started_us: u64,
    pub received_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}
