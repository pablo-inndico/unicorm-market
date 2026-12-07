//! Explicit allocation policy; legacy replay does not inherit deployment capacities.
use super::*;
use crate::{EvidenceReplayEnvelope, EvidenceResourcePolicy};
impl MarketEvidenceStage {
    /// Full immutable Settings are shared unchanged; resources only bound event retention.
    pub fn with_resources(
        settings: Option<SharedSettingsSnapshot>,
        resources: EvidenceResourcePolicy,
    ) -> Self {
        let policy = settings.as_ref().map(|snapshot| snapshot.candidate());
        let replay_policy = EvidenceReplayPolicy {
            market_pair: policy.map_or_else(
                || "UNAVAILABLE".to_owned(),
                |value| value.pair().as_str().to_owned(),
            ),
            evidence_set_version: policy.map_or_else(
                || "institutional-public-v1".to_owned(),
                |value| value.evidence_set_version.clone(),
            ),
            source_revision: settings.as_ref().map_or(0, |value| value.revision()),
            source_fingerprint: settings.as_ref().map_or(0, |value| value.fingerprint()),
            window_us: policy.map_or_else(
                || DEFAULT_EVIDENCE_WINDOW_US,
                |value| value.operation_profile().policy.fast_window_us,
            ),
            futures_freshness_us: policy.map_or(DEFAULT_FUTURES_FRESHNESS_US, |value| {
                value.futures_freshness_us
            }),
            spot_freshness_us: policy
                .map_or(DEFAULT_SPOT_FRESHNESS_US, |value| value.spot_freshness_us),
            interest_freshness_us: policy.map_or(DEFAULT_INTEREST_FRESHNESS_US, |value| {
                value.open_interest_freshness_us
            }),
            liquidation_freshness_us: policy.map_or(DEFAULT_LIQUIDATION_FRESHNESS_US, |value| {
                value.liquidation_freshness_us
            }),
            max_cross_source_skew_us: policy
                .map_or(DEFAULT_MAX_SKEW_US, |value| value.max_cross_source_skew_us),
        };
        Self::new(settings, replay_policy, resources)
    }
    pub fn resource_policy(&self) -> EvidenceResourcePolicy {
        self.resources
    }
    /// Reproduce both calculation and allocation semantics; never infer resource version.
    pub fn replay_envelope(&self) -> EvidenceReplayEnvelope {
        EvidenceReplayEnvelope {
            calculation: self.replay_policy.clone(),
            resources: self.resources,
        }
    }
    pub fn from_replay_envelope(e: EvidenceReplayEnvelope) -> Self {
        Self::new(None, e.calculation, e.resources)
    }
    pub fn apply_replay_envelope(&mut self, e: EvidenceReplayEnvelope) {
        if self.resources == e.resources
            && same_replay_calculation_policy(&self.replay_policy, &e.calculation)
        {
            self.snapshot.source_revision = e.calculation.source_revision;
            self.snapshot.source_fingerprint = e.calculation.source_fingerprint;
            self.snapshot.evidence_set_version = e.calculation.evidence_set_version.clone();
            self.replay_policy = e.calculation;
        } else {
            *self = Self::from_replay_envelope(e);
        }
    }
}
