//! Bounded fast/slow market context aggregation.
//!
//! This module measures whether context is available. It does not create a
//! directional decision, target, stop, or entry authority.

pub use crate::context_features::ContextFeatures;
use crate::context_features::{RollingContext, point_from_market};
pub use crate::context_replay::{HorizonCoverage, measure_horizon_coverage};
use crate::{
    BasisPoints, ContextWindowPolicy, DurationMicros, MarketStateSnapshot, OperationProfile,
    SharedSettingsSnapshot,
};

const CANDIDATE_IMBALANCE: f64 = 0.10;

#[derive(Clone, Debug, PartialEq)]
pub struct ContextSnapshot {
    pub policy: ContextWindowPolicy,
    pub fast: ContextFeatures,
    pub slow: ContextFeatures,
    pub signal_life_us: DurationMicros,
    pub candidate_observations: u64,
    pub net_value_observations: u64,
    pub barrier_status: &'static str,
    pub payoff_status: &'static str,
    pub explicit_cost_bps: BasisPoints,
    pub uncertainty_bps: BasisPoints,
    pub conservative_cost_bps: BasisPoints,
    pub cadence_us: DurationMicros,
    pub last_sample_index: Option<u64>,
    pub last_tick_us: u64,
    pub expected_samples: u64,
    pub observed_samples: u64,
    pub missing_samples: u64,
    pub late_samples: u64,
    pub latest_source_age_us: DurationMicros,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

pub struct ContextAggregator {
    settings: Option<SharedSettingsSnapshot>,
    policy: ContextWindowPolicy,
    profile: OperationProfile,
    fast: RollingContext,
    slow: RollingContext,
    last_signal_sign: i8,
    signal_started_us: Option<u64>,
    candidate_observations: u64,
    last_sample_index: Option<u64>,
    last_tick_us: u64,
    expected_samples: u64,
    observed_samples: u64,
    missing_samples: u64,
    late_samples: u64,
    latest_source_age_us: u64,
    current_slot_valid: bool,
}

impl ContextAggregator {
    #[must_use]
    pub fn new(policy: ContextWindowPolicy, profile: OperationProfile) -> Self {
        Self {
            settings: None,
            policy,
            profile,
            fast: RollingContext::new(policy.fast_window_us, policy.decision_cadence_us),
            slow: RollingContext::new(policy.slow_window_us, policy.decision_cadence_us),
            last_signal_sign: 0,
            signal_started_us: None,
            candidate_observations: 0,
            last_sample_index: None,
            last_tick_us: 0,
            expected_samples: 0,
            observed_samples: 0,
            missing_samples: 0,
            late_samples: 0,
            latest_source_age_us: 0,
            current_slot_valid: false,
        }
    }

    /// Builds context from the complete runtime settings authority while
    /// deriving only the operation profile owned by this module.
    #[must_use]
    pub fn from_settings(settings: Option<SharedSettingsSnapshot>) -> Self {
        let (policy, profile) = settings.as_ref().map_or_else(
            || {
                let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
                (policy, OperationProfile::from_policy(policy, 0.0, 0.0, 0.0))
            },
            |snapshot| {
                let profile = snapshot.operation_profile();
                (profile.policy, profile)
            },
        );
        let mut aggregator = Self::new(policy, profile);
        aggregator.settings = settings;
        aggregator
    }

    /// Replaces the complete Settings authority and resets derived context
    /// only when its market or temporal policy changes.
    pub fn apply_settings_snapshot(&mut self, settings: SharedSettingsSnapshot) {
        let profile = settings.operation_profile();
        let same_market = self
            .settings
            .as_ref()
            .is_some_and(|current| current.pair() == settings.pair());
        if same_market && self.policy == profile.policy {
            self.settings = Some(settings);
            self.profile = profile;
            return;
        }
        *self = Self::from_settings(Some(settings));
    }

    /// Applies a persisted replay profile while preserving cadence history
    /// only when its temporal policy is unchanged.
    pub fn apply_replay_profile(&mut self, policy: ContextWindowPolicy, profile: OperationProfile) {
        if self.policy == policy {
            self.profile = profile;
        } else {
            *self = Self::new(policy, profile);
        }
    }

    #[must_use]
    pub fn settings_snapshot(&self) -> Option<&SharedSettingsSnapshot> {
        self.settings.as_ref()
    }

    #[must_use]
    pub fn unavailable(policy: ContextWindowPolicy) -> Self {
        let profile = OperationProfile::from_policy(policy, 0.0, 0.0, 0.0);
        Self::new(policy, profile)
    }

    pub fn update(
        &mut self,
        at_us: u64,
        market: &MarketStateSnapshot,
        fallback_price: Option<f64>,
    ) -> ContextSnapshot {
        self.sample_at(at_us, market, fallback_price)
    }

    /// Samples the latest causally available canonical state on the policy cadence.
    pub fn sample_at(
        &mut self,
        at_us: u64,
        market: &MarketStateSnapshot,
        fallback_price: Option<f64>,
    ) -> ContextSnapshot {
        let cadence = self.policy.decision_cadence_us.max(1);
        let sample_index = at_us / cadence;
        let tick_us = sample_index.saturating_mul(cadence);
        if self.last_sample_index == Some(sample_index) {
            return self.snapshot();
        }
        if self
            .last_sample_index
            .is_some_and(|last| sample_index < last)
        {
            self.late_samples = self.late_samples.saturating_add(1);
            return self.snapshot();
        }
        let newly_expected = self
            .last_sample_index
            .map_or(1, |last| sample_index.saturating_sub(last));
        self.expected_samples = self.expected_samples.saturating_add(newly_expected);
        self.missing_samples = self
            .missing_samples
            .saturating_add(newly_expected.saturating_sub(1));
        self.last_sample_index = Some(sample_index);
        self.last_tick_us = tick_us;
        self.current_slot_valid = false;
        let Some(source_age_us) = at_us.checked_sub(market.last_receive_time_us) else {
            self.late_samples = self.late_samples.saturating_add(1);
            self.missing_samples = self.missing_samples.saturating_add(1);
            return self.snapshot();
        };
        self.latest_source_age_us = source_age_us;
        if market.validity != crate::BookValidity::Valid {
            self.missing_samples = self.missing_samples.saturating_add(1);
            return self.snapshot();
        }
        let Some(point) = point_from_market(
            tick_us,
            sample_index,
            market,
            fallback_price,
            self.fast.previous_mid,
            source_age_us,
        ) else {
            self.missing_samples = self.missing_samples.saturating_add(1);
            return self.snapshot();
        };
        self.fast.push(point);
        self.slow.push(point);
        self.current_slot_valid = true;
        self.observed_samples = self.observed_samples.saturating_add(1);
        let sign = if point.depth_imbalance >= CANDIDATE_IMBALANCE {
            1
        } else if point.depth_imbalance <= -CANDIDATE_IMBALANCE {
            -1
        } else {
            0
        };
        if sign == 0 {
            self.last_signal_sign = 0;
            self.signal_started_us = None;
        } else if sign != self.last_signal_sign {
            self.last_signal_sign = sign;
            self.signal_started_us = Some(tick_us);
        }
        let fast = self.fast.features();
        if fast.ready && sign != 0 {
            self.candidate_observations = self.candidate_observations.saturating_add(1);
        }
        self.snapshot()
    }

    #[must_use]
    pub fn snapshot(&self) -> ContextSnapshot {
        let mut fast = self.fast.features();
        let mut slow = self.slow.features();
        if !self.current_slot_valid {
            revoke_current_slot(&mut fast, self.latest_source_age_us);
            revoke_current_slot(&mut slow, self.latest_source_age_us);
        }
        let signal_life_us = self
            .signal_started_us
            .map(|start| {
                self.fast
                    .points
                    .back()
                    .map_or(0, |p| p.at_us.saturating_sub(start))
            })
            .unwrap_or(0);
        let net_value_observations = 0;
        ContextSnapshot {
            policy: self.policy,
            fast,
            slow,
            signal_life_us,
            candidate_observations: self.candidate_observations,
            net_value_observations,
            barrier_status: self.profile.target_authority.as_str(),
            payoff_status: "UNAVAILABLE",
            explicit_cost_bps: self.profile.explicit_cost_bps(),
            uncertainty_bps: self.profile.spread_uncertainty_bps,
            conservative_cost_bps: self.profile.conservative_cost_bps(),
            cadence_us: self.policy.decision_cadence_us,
            last_sample_index: self.last_sample_index,
            last_tick_us: self.last_tick_us,
            expected_samples: self.expected_samples,
            observed_samples: self.observed_samples,
            missing_samples: self.missing_samples,
            late_samples: self.late_samples,
            latest_source_age_us: self.latest_source_age_us,
            source_revision: self.settings.as_ref().map_or(0, |value| value.revision()),
            source_fingerprint: self
                .settings
                .as_ref()
                .map_or(0, |value| value.fingerprint()),
        }
    }

    #[must_use]
    pub fn next_tick_us(&self) -> u64 {
        self.last_sample_index.map_or(0, |index| {
            index
                .saturating_add(1)
                .saturating_mul(self.policy.decision_cadence_us)
        })
    }
}

fn revoke_current_slot(features: &mut ContextFeatures, source_age_us: u64) {
    features.ready = false;
    features.valid_book = false;
    features.latest_source_age_us = source_age_us;
}

#[cfg(test)]
#[path = "context_spec.rs"]
mod spec;
