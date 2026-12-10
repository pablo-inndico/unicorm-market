//! F3 position fractions are distinct from global and top-trader account counts.
use crate::{AdapterPairIdentity, FuturesMarketFamily};
use v2_runtime_core::{DurationMicros, Fraction, Ratio, UnixMicros};

/// Initial request-derived provider period, independent of operation windows.
pub const TOP_TRADER_POSITION_PERIOD_US: DurationMicros = 300_000_000;
/// Fixed USD-M F3 path; response keys alone cannot establish population.
pub const TOP_TRADER_POSITION_ROUTE: &str = "/futures/data/topLongShortPositionRatio";

/// Net positions of the highest-margin20% trader population; never account counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionPopulation {
    HighestMarginTwentyPercentPositions,
}

/// Access metadata only, never an API key or authority to authenticate HTTP.
/// A future transport must independently obtain a private process-secret handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionAccess {
    Missing,
    Rejected,
    Ready { rotation_generation: u64 },
}

/// External projection of the complete applied Settings; no secret or backfill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionRatioRequest {
    pub market_family: FuturesMarketFamily,
    pub symbol: AdapterPairIdentity,
    pub period_us: DurationMicros,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
    pub access: TopTraderPositionAccess,
}

/// Original F3 provider values; account-named JSON keys mean POSITION fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
/// F2 values cannot be relabelled merely because clocks and scalar layouts match.
/// ```compile_fail
/// use v2_market_data_binance::positioning::{TopTraderAccountRatioSample, TopTraderPositionRatioSample};
/// fn relabel(account: TopTraderAccountRatioSample) -> TopTraderPositionRatioSample { account }
/// ```
pub struct TopTraderPositionRatioSample {
    pub request: TopTraderPositionRatioRequest,
    pub long_short_ratio: Ratio,
    pub long_position_fraction: Fraction,
    pub short_position_fraction: Fraction,
    pub period_end_us: UnixMicros,
    pub request_started_us: UnixMicros,
    pub received_at_us: UnixMicros,
}
impl TopTraderPositionRatioSample {
    /// Request route establishes population; payload keys alone cannot prove it.
    pub const fn population(&self) -> TopTraderPositionPopulation {
        TopTraderPositionPopulation::HighestMarginTwentyPercentPositions
    }
}

/// Empty provider output is not a zero ratio or an authentication success.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TopTraderPositionRatioResponse {
    Reported(TopTraderPositionRatioSample),
    NotReported {
        request: TopTraderPositionRatioRequest,
        request_started_us: UnixMicros,
        received_at_us: UnixMicros,
    },
}

/// Closed static diagnostics; no provider body, server message or secret text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionRatioError {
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
impl std::fmt::Display for TopTraderPositionRatioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MissingCredential => "top-position credential unavailable",
            Self::RejectedCredential => "top-position credential rejected",
            Self::InvalidRequest => "invalid top-position request identity",
            Self::InvalidClock => "invalid top-position request/receive clock",
            Self::ResponseTooLarge => "top-position response exceeds byte limit",
            Self::InvalidJson => "invalid top-position JSON",
            Self::InvalidShape => "invalid top-position response shape",
            Self::UnexpectedFields => "unsupported top-position response fields",
            Self::InvalidSymbol => "top-position response symbol mismatch",
            Self::InvalidValue => "invalid top-position provider value",
            Self::InvalidProviderTime => "invalid top-position provider time",
        })
    }
}
impl std::error::Error for TopTraderPositionRatioError {}
