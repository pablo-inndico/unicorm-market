//! Value-free operational receipts, distinct from provider samples.
use crate::{
    DataClass, IdentityError, IdentityProvenance, LimitationCode as L, LimitationSet, MarketFamily,
    ObservationFamily, ObservationHeader, SampledSourceReason, SourceRoute, VenueId,
};
use v2_runtime_core::UnixMicros;

/// Stable tag15/version1 reason codes. Assessments are never bound requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum GlobalAccountQualityKind {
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
}
impl GlobalAccountQualityKind {
    pub const ALL: [Self; 24] = [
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
pub struct GlobalAccountSamplerTelemetry {
    pub last_request_sequence: u64,
    pub requests: u64,
    pub rate_limits: u64,
    pub queue_capacity: usize,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub dropped_outputs: u64,
    pub backoff_us: u64,
}

impl GlobalAccountSamplerTelemetry {
    fn is_valid(self) -> bool {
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

/// A quality receipt contains no prices, ratios, fractions or derived metrics.
/// Header E/R denote assessment time; optional clocks below are original receipts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GlobalAccountQuality {
    pub assessment_sequence: u64,
    pub assessed_at_us: UnixMicros,
    pub kind: GlobalAccountQualityKind,
    pub request_sequence: Option<u64>,
    pub request_started_us: Option<UnixMicros>,
    pub received_at_us: Option<UnixMicros>,
    pub period_end_us: Option<UnixMicros>,
    pub unknown_lineage_overflows: u64,
    pub sampler_reason: Option<SampledSourceReason>,
    pub telemetry: Option<GlobalAccountSamplerTelemetry>,
}
impl GlobalAccountQuality {
    /// Canonical field presence and operational consistency; no wall-time read.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        use GlobalAccountQualityKind::*;
        if self.assessment_sequence == 0
            || self.assessed_at_us == 0
            || self.request_sequence == Some(0)
            || self.request_started_us == Some(0)
            || self.received_at_us == Some(0)
            || self.period_end_us == Some(0)
            || self.received_at_us.is_some_and(|r| r > self.assessed_at_us)
            || self
                .request_started_us
                .is_some_and(|s| self.received_at_us.is_none_or(|r| s > r))
            || self
                .period_end_us
                .is_some_and(|e| self.received_at_us.is_none_or(|r| e > r))
            || self.telemetry.is_some_and(|t| !t.is_valid())
        {
            return false;
        }
        let clockless = self.request_started_us.is_none()
            && self.received_at_us.is_none()
            && self.period_end_us.is_none();
        let bare = self.unknown_lineage_overflows == 0
            && self.sampler_reason.is_none()
            && self.telemetry.is_none();
        let receipt = self.request_sequence.is_some()
            && self.request_started_us.is_some()
            && self.received_at_us.is_some();
        let unbound =
            self.request_sequence.is_none() && clockless && self.unknown_lineage_overflows == 0;
        match self.kind {
            ProviderNotReported => receipt && self.period_end_us.is_none() && bare,
            Cancelled | Dns | Timeout | Transport | Protocol | RateLimited | Oversized | Parse => {
                self.request_sequence.is_some() && clockless && bare
            }
            OutputSaturated | OutputDisconnected | AccountingUnavailable | ShutdownRetired => {
                receipt && bare
            }
            UnknownLineage => {
                clockless
                    && self.unknown_lineage_overflows > 0
                    && self.sampler_reason.is_none()
                    && self.telemetry.is_none()
            }
            PolicyUpgradeRequired | StartFailed | RuntimeStartFailed | WorkerDisconnected => {
                unbound && bare
            }
            Starting | Healthy | Stopped => {
                unbound
                    && self.sampler_reason.is_none()
                    && self.telemetry.is_none_or(|t| t.backoff_us == 0)
                    && (self.kind != Healthy || self.telemetry.is_some_and(|t| t.requests > 0))
            }
            SamplerRateLimited => {
                unbound
                    && self.sampler_reason == Some(SampledSourceReason::RateLimited)
                    && self.telemetry.is_some_and(|t| t.rate_limits > 0)
            }
            SamplerSaturated => {
                unbound
                    && self.sampler_reason == Some(SampledSourceReason::OutputSaturated)
                    && self.telemetry.is_some_and(|t| t.dropped_outputs > 0)
            }
            SamplerUnavailable => {
                unbound
                    && self.telemetry.is_some_and(|t| {
                        t.requests > 0
                            || !matches!(
                                self.sampler_reason,
                                Some(
                                    SampledSourceReason::ProviderNotReported
                                        | SampledSourceReason::Dns
                                        | SampledSourceReason::Timeout
                                        | SampledSourceReason::Transport
                                        | SampledSourceReason::ResponseOversized
                                        | SampledSourceReason::Parse
                                )
                            )
                    })
                    && matches!(
                        self.sampler_reason,
                        Some(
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
                        )
                    )
            }
        }
    }
    /// Exact source/class/time/limitation binding with native sequence unreported.
    #[must_use]
    pub fn matches_header(&self, header: &ObservationHeader) -> bool {
        let source = header.sample.source;
        self.is_valid()
            && header.schema_version == crate::OBSERVATION_SCHEMA_VERSION
            && header.data_class == DataClass::QualityMetadata
            && header.family == ObservationFamily::GlobalAccountRatio
            && source.venue == VenueId::Binance
            && source.market_family == MarketFamily::UsdM
            && source.route == SourceRoute::GlobalAccountRatio
            && source.provenance == IdentityProvenance::RouteConfigured
            && source.source_generation > 0
            && source.settings_revision > 0
            && header.sample.provider_sequence == 0
            && header.sample.event_time_us == self.assessed_at_us
            && header.sample.receive_time_us == self.assessed_at_us
            && header.limitations == self.limitations()
    }
    /// Closed limitations owned by this operational cause, not a market signal.
    #[must_use]
    pub fn limitations(&self) -> LimitationSet {
        use GlobalAccountQualityKind::*;
        match self.kind {
            Healthy => LimitationSet::default(),
            ProviderNotReported => LimitationSet::from_codes([L::ProviderNotReported]),
            RateLimited | SamplerRateLimited => LimitationSet::from_codes([L::RateLimited]),
            OutputSaturated | SamplerSaturated => {
                LimitationSet::from_codes([L::SourceSaturated, L::AdmissionLoss])
            }
            StartFailed | RuntimeStartFailed => {
                LimitationSet::from_codes([L::SourceStartFailed, L::SourceUnavailable])
            }
            OutputDisconnected | AccountingUnavailable | ShutdownRetired | UnknownLineage => {
                LimitationSet::from_codes([L::AdmissionLoss, L::SourceUnavailable])
            }
            SamplerUnavailable
                if self.sampler_reason == Some(SampledSourceReason::ProviderNotReported) =>
            {
                LimitationSet::from_codes([L::ProviderNotReported])
            }
            SamplerUnavailable
                if matches!(
                    self.sampler_reason,
                    Some(
                        SampledSourceReason::StartFailed | SampledSourceReason::RuntimeStartFailed
                    )
                ) =>
            {
                LimitationSet::from_codes([L::SourceStartFailed, L::SourceUnavailable])
            }
            _ => LimitationSet::from_codes([L::SourceUnavailable]),
        }
    }
}
#[cfg(test)]
#[path = "quality_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "quality_telemetry_spec.rs"]
mod telemetry_spec;
