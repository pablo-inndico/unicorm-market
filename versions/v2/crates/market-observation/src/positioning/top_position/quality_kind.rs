//! F3 operational reason codes and generation-scoped telemetry, no market values.
use crate::IdentityError;

/// Closed F3/version1 reason codes. Assessments are never bound requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TopTraderPositionQualityKind {
    ProviderNotReported = 1,
    Cancelled = 2,
    Dns = 3,
    Timeout = 4,
    Transport = 5,
    Protocol = 6,
    RateLimited = 7,
    Oversized = 8,
    Parse = 9,
    OutputSaturated = 10,
    OutputDisconnected = 11,
    AccountingUnavailable = 12,
    ShutdownRetired = 13,
    UnknownLineage = 14,
    PolicyUpgradeRequired = 15,
    Starting = 16,
    Healthy = 17,
    Stopped = 18,
    StartFailed = 19,
    RuntimeStartFailed = 20,
    WorkerDisconnected = 21,
    SamplerRateLimited = 22,
    SamplerSaturated = 23,
    SamplerUnavailable = 24,
    MissingCredential = 25,
    AccessRejected = 26,
}
impl TopTraderPositionQualityKind {
    pub const ALL: [Self; 26] = [
        Self::ProviderNotReported,
        Self::Cancelled,
        Self::Dns,
        Self::Timeout,
        Self::Transport,
        Self::Protocol,
        Self::RateLimited,
        Self::Oversized,
        Self::Parse,
        Self::OutputSaturated,
        Self::OutputDisconnected,
        Self::AccountingUnavailable,
        Self::ShutdownRetired,
        Self::UnknownLineage,
        Self::PolicyUpgradeRequired,
        Self::Starting,
        Self::Healthy,
        Self::Stopped,
        Self::StartFailed,
        Self::RuntimeStartFailed,
        Self::WorkerDisconnected,
        Self::SamplerRateLimited,
        Self::SamplerSaturated,
        Self::SamplerUnavailable,
        Self::MissingCredential,
        Self::AccessRejected,
    ];
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }
    pub fn from_code(code: u8) -> Result<Self, IdentityError> {
        code.checked_sub(1)
            .and_then(|i| Self::ALL.get(usize::from(i)))
            .copied()
            .ok_or(IdentityError::UnknownCode)
    }
}

/// Generation-scoped counters AS ASSESSED, not provenance for a bound request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionSamplerTelemetry {
    pub last_request_sequence: u64,
    pub requests: u64,
    pub rate_limits: u64,
    pub queue_capacity: usize,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub dropped_outputs: u64,
    pub backoff_us: u64,
}

impl TopTraderPositionSamplerTelemetry {
    pub(super) fn is_valid(self) -> bool {
        let Ok(peak) = u64::try_from(self.queue_high_water) else {
            return false;
        };
        let minimum_requests = peak
            .checked_add(self.dropped_outputs)
            .and_then(|n| n.checked_add(self.rate_limits));
        self.queue_capacity > 0
            && self.queue_depth <= self.queue_high_water
            && self.queue_high_water <= self.queue_capacity
            && self.last_request_sequence == self.requests
            && minimum_requests.is_some_and(|n| n <= self.requests)
            && (self.dropped_outputs == 0 || self.queue_high_water == self.queue_capacity)
    }
}
