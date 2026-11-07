use crate::{AdapterPairIdentity, FuturesMarketFamily};
use v2_runtime_core::{DurationMicros, Fraction, Ratio, UnixMicros};

/// Canonical duration of the only initially supported provider period (`5m`).
pub const GLOBAL_ACCOUNT_PERIOD_US: DurationMicros = 300_000_000;

/// External request identity projected from the complete applied Settings.
/// No credential, account identifier, historical range or trading authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GlobalAccountRatioRequest {
    pub market_family: FuturesMarketFamily,
    pub symbol: AdapterPairIdentity,
    pub period_us: DurationMicros,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

/// Reported GLOBAL ACCOUNT population, not positions, trades or V2 arithmetic.
/// The payload symbol is verified against request.symbol. The period is not
/// echoed by Binance; its identity remains explicitly request-derived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalAccountRatioSample {
    pub request: GlobalAccountRatioRequest,
    /// Reported ratio may exceed one; it is not reconstructed from fractions.
    pub long_short_ratio: Ratio,
    pub long_account_fraction: Fraction,
    pub short_account_fraction: Fraction,
    pub period_end_us: UnixMicros,
    pub request_started_us: UnixMicros,
    pub received_at_us: UnixMicros,
}

/// An empty response retains request/receive identity without inventing a fact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlobalAccountRatioResponse {
    Reported(GlobalAccountRatioSample),
    NotReported {
        request: GlobalAccountRatioRequest,
        request_started_us: UnixMicros,
        received_at_us: UnixMicros,
    },
}

/// Closed input refusal; provider bodies and values cannot enter diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalAccountRatioError {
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

impl std::fmt::Display for GlobalAccountRatioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidRequest => "invalid global-account request identity",
            Self::InvalidClock => "invalid global-account request/receive clock",
            Self::ResponseTooLarge => "global-account response exceeds byte limit",
            Self::InvalidJson => "invalid global-account JSON",
            Self::InvalidShape => "invalid global-account response shape",
            Self::UnexpectedFields => "unsupported global-account response fields",
            Self::InvalidSymbol => "global-account response symbol mismatch",
            Self::InvalidValue => "invalid global-account provider value",
            Self::InvalidProviderTime => "invalid global-account provider time",
        })
    }
}

impl std::error::Error for GlobalAccountRatioError {}
