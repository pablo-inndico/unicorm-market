//! F2 accounts are not global accounts or position-weighted trader aggregates.
use crate::{AdapterPairIdentity, FuturesMarketFamily};
use v2_runtime_core::{DurationMicros, Fraction, Ratio, UnixMicros};

/// Initial request-derived provider period, independent of operation windows.
pub const TOP_TRADER_ACCOUNT_PERIOD_US: DurationMicros = 300_000_000;
/// Fixed USD-M F2 path; response keys alone cannot establish population.
pub const TOP_TRADER_ACCOUNT_ROUTE: &str = "/futures/data/topLongShortAccountRatio";

/// Highest-margin20% population; each account with an open position counts once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountPopulation {
    HighestMarginTwentyPercentAccounts,
}

/// Access metadata only, never an API key or authority to authenticate HTTP.
/// A future transport must independently obtain a private process-secret handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountAccess {
    Missing,
    Rejected,
    Ready { rotation_generation: u64 },
}

/// External projection of the complete applied Settings; no secret or backfill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderAccountRatioRequest {
    pub market_family: FuturesMarketFamily,
    pub symbol: AdapterPairIdentity,
    pub period_us: DurationMicros,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
    pub access: TopTraderAccountAccess,
}

/// Original provider values for F2, without reconstruction from the fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopTraderAccountRatioSample {
    pub request: TopTraderAccountRatioRequest,
    pub long_short_ratio: Ratio,
    pub long_account_fraction: Fraction,
    pub short_account_fraction: Fraction,
    pub period_end_us: UnixMicros,
    pub request_started_us: UnixMicros,
    pub received_at_us: UnixMicros,
}
impl TopTraderAccountRatioSample {
    /// Request route establishes population; payload keys alone cannot prove it.
    pub const fn population(&self) -> TopTraderAccountPopulation {
        TopTraderAccountPopulation::HighestMarginTwentyPercentAccounts
    }
}

/// Empty provider output is not a zero ratio or an authentication success.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TopTraderAccountRatioResponse {
    Reported(TopTraderAccountRatioSample),
    NotReported {
        request: TopTraderAccountRatioRequest,
        request_started_us: UnixMicros,
        received_at_us: UnixMicros,
    },
}

/// Closed static diagnostics; no provider body, server message or secret text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountRatioError {
    MissingCredential,
    RejectedCredential,
    InvalidRequest,
    InvalidClock,
    ResponseTooLarge,
    InvalidJson,
    InvalidShape,
    UnexpectedFields,
    InvalidSymbol,
    InvalidValue,
    InvalidProviderTime,
}
impl std::fmt::Display for TopTraderAccountRatioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MissingCredential => "top-account credential unavailable",
            Self::RejectedCredential => "top-account credential rejected",
            Self::InvalidRequest => "invalid top-account request identity",
            Self::InvalidClock => "invalid top-account request/receive clock",
            Self::ResponseTooLarge => "top-account response exceeds byte limit",
            Self::InvalidJson => "invalid top-account JSON",
            Self::InvalidShape => "invalid top-account response shape",
            Self::UnexpectedFields => "unsupported top-account response fields",
            Self::InvalidSymbol => "top-account response symbol mismatch",
            Self::InvalidValue => "invalid top-account provider value",
            Self::InvalidProviderTime => "invalid top-account provider time",
        })
    }
}
impl std::error::Error for TopTraderAccountRatioError {}
