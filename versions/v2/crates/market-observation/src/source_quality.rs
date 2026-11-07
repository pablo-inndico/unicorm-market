use crate::{
    IdentityError, IdentityProvenance, LimitationCode, LimitationSet, MarketFamily,
    ObservationFamily, ProviderSampleIdentity, SourceRoute, VenueId,
};

/// Runtime-owned state of one independently sampled source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SampledSourceState {
    Starting,
    Healthy,
    Unavailable,
    RateLimited,
    Saturated,
    Stopped,
}

impl SampledSourceState {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Starting => 1,
            Self::Healthy => 2,
            Self::Unavailable => 3,
            Self::RateLimited => 4,
            Self::Saturated => 5,
            Self::Stopped => 6,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
        match code {
            1 => Ok(Self::Starting),
            2 => Ok(Self::Healthy),
            3 => Ok(Self::Unavailable),
            4 => Ok(Self::RateLimited),
            5 => Ok(Self::Saturated),
            6 => Ok(Self::Stopped),
            _ => Err(IdentityError::UnknownCode),
        }
    }
}

/// Closed operational reason; values describe source health, never market behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SampledSourceReason {
    None,
    ProviderNotReported,
    StartFailed,
    RuntimeStartFailed,
    Dns,
    Timeout,
    Transport,
    Protocol,
    RateLimited,
    ResponseOversized,
    Parse,
    OutputSaturated,
    WorkerDisconnected,
}

impl SampledSourceReason {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::ProviderNotReported => 1,
            Self::StartFailed => 2,
            Self::RuntimeStartFailed => 3,
            Self::Dns => 4,
            Self::Timeout => 5,
            Self::Transport => 6,
            Self::Protocol => 7,
            Self::RateLimited => 8,
            Self::ResponseOversized => 9,
            Self::Parse => 10,
            Self::OutputSaturated => 11,
            Self::WorkerDisconnected => 12,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
        match code {
            0 => Ok(Self::None),
            1 => Ok(Self::ProviderNotReported),
            2 => Ok(Self::StartFailed),
            3 => Ok(Self::RuntimeStartFailed),
            4 => Ok(Self::Dns),
            5 => Ok(Self::Timeout),
            6 => Ok(Self::Transport),
            7 => Ok(Self::Protocol),
            8 => Ok(Self::RateLimited),
            9 => Ok(Self::ResponseOversized),
            10 => Ok(Self::Parse),
            11 => Ok(Self::OutputSaturated),
            12 => Ok(Self::WorkerDisconnected),
            _ => Err(IdentityError::UnknownCode),
        }
    }

    #[must_use]
    pub fn limitations(self) -> LimitationSet {
        let code = match self {
            Self::None => return LimitationSet::default(),
            Self::ProviderNotReported => LimitationCode::ProviderNotReported,
            Self::RateLimited => LimitationCode::RateLimited,
            Self::OutputSaturated => LimitationCode::SourceSaturated,
            Self::StartFailed | Self::RuntimeStartFailed => LimitationCode::SourceStartFailed,
            Self::Dns
            | Self::Timeout
            | Self::Transport
            | Self::Protocol
            | Self::ResponseOversized
            | Self::Parse
            | Self::WorkerDisconnected => LimitationCode::SourceUnavailable,
        };
        LimitationSet::from_codes([code])
    }
}

/// Bounded source-quality datum persisted and replayed separately from market values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceSourceQuality {
    pub family: ObservationFamily,
    pub identity: ProviderSampleIdentity,
    pub state: SampledSourceState,
    pub reason: SampledSourceReason,
    pub requests: u64,
    pub provider_weight: u64,
    pub rate_limits: u64,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub dropped_outputs: u64,
    pub backoff_us: u64,
    pub limitations: LimitationSet,
}

impl ReferenceSourceQuality {
    #[must_use]
    pub const fn supports_family(family: ObservationFamily) -> bool {
        matches!(
            family,
            ObservationFamily::FundingPolicy | ObservationFamily::ProviderBasis
        )
    }

    /// Verifies the closed operational contract without consulting an adapter.
    #[must_use]
    pub fn is_semantically_valid(self) -> bool {
        let expected_route = match self.family {
            ObservationFamily::FundingPolicy => SourceRoute::FundingPolicy,
            ObservationFamily::ProviderBasis => SourceRoute::ProviderBasis,
            _ => return false,
        };
        let source = self.identity.source;
        source.venue == VenueId::Binance
            && source.market_family == MarketFamily::UsdM
            && source.route == expected_route
            && source.provenance == IdentityProvenance::PayloadVerified
            && source.source_generation > 0
            && self.queue_depth <= self.queue_high_water
            && self.limitations == self.reason.limitations()
            && state_reason_is_valid(self.state, self.reason)
    }
}

fn state_reason_is_valid(state: SampledSourceState, reason: SampledSourceReason) -> bool {
    match state {
        SampledSourceState::Starting
        | SampledSourceState::Healthy
        | SampledSourceState::Stopped => reason == SampledSourceReason::None,
        SampledSourceState::RateLimited => reason == SampledSourceReason::RateLimited,
        SampledSourceState::Saturated => reason == SampledSourceReason::OutputSaturated,
        SampledSourceState::Unavailable => matches!(
            reason,
            SampledSourceReason::ProviderNotReported
                | SampledSourceReason::StartFailed
                | SampledSourceReason::RuntimeStartFailed
                | SampledSourceReason::Dns
                | SampledSourceReason::Timeout
                | SampledSourceReason::Transport
                | SampledSourceReason::Protocol
                | SampledSourceReason::ResponseOversized
                | SampledSourceReason::Parse
                | SampledSourceReason::WorkerDisconnected
        ),
    }
}
