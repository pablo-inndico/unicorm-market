//! Value-free operational receipts, distinct from provider samples.
pub use super::quality_kind::{TopTraderPositionQualityKind, TopTraderPositionSamplerTelemetry};
use crate::{
    DataClass, IdentityProvenance, LimitationCode as L, LimitationSet, MarketFamily,
    ObservationFamily, ObservationHeader, SampledSourceReason, SourceRoute, VenueId,
};
use v2_runtime_core::UnixMicros;

/// A quality receipt contains no prices, ratios, fractions or derived metrics.
/// Header E/R denote assessment time; optional clocks below are original receipts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionQuality {
    pub assessment_sequence: u64,
    pub assessed_at_us: UnixMicros,
    pub kind: TopTraderPositionQualityKind,
    pub request_sequence: Option<u64>,
    pub request_started_us: Option<UnixMicros>,
    pub received_at_us: Option<UnixMicros>,
    pub period_end_us: Option<UnixMicros>,
    pub unknown_lineage_overflows: u64,
    pub sampler_reason: Option<SampledSourceReason>,
    pub telemetry: Option<TopTraderPositionSamplerTelemetry>,
}
impl TopTraderPositionQuality {
    /// Canonical field presence and operational consistency; no wall-time read.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        use TopTraderPositionQualityKind::*;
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
            MissingCredential => unbound && bare,
            AccessRejected => self.request_sequence.is_some() && clockless && bare,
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
            && header.family == ObservationFamily::TopTraderPositionRatio
            && source.venue == VenueId::Binance
            && source.market_family == MarketFamily::UsdM
            && source.route == SourceRoute::TopTraderPositionRatio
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
        use TopTraderPositionQualityKind::*;
        match self.kind {
            MissingCredential | AccessRejected => {
                LimitationSet::from_codes([L::CredentialUnavailable, L::SourceUnavailable])
            }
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
