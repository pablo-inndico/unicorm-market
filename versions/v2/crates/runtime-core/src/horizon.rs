//! Operation authority and deterministic multi-scale context policy.
//!
//! The operator selects one operation horizon. Fast and slow windows are
//! derived here so they cannot silently become competing entry authorities.

use crate::{BasisPoints, DurationMicros};

pub const CONTEXT_POLICY_VERSION: &str = "context-policy-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeoutPolicy {
    CloseAtMaxHolding,
}

impl TimeoutPolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CloseAtMaxHolding => "close-at-max-holding",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BarrierAuthority {
    Unavailable,
}

impl BarrierAuthority {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "UNAVAILABLE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextWindowPolicy {
    pub operation_horizon_us: DurationMicros,
    pub fast_window_us: DurationMicros,
    pub slow_window_us: DurationMicros,
    pub decision_cadence_us: DurationMicros,
    pub max_holding_us: DurationMicros,
    pub warmup_us: DurationMicros,
    pub profile_expiry_us: DurationMicros,
    pub timeout_policy: TimeoutPolicy,
    pub version: &'static str,
}

impl ContextWindowPolicy {
    #[must_use]
    pub fn from_operation_horizon(operation_horizon_us: DurationMicros) -> Self {
        let horizon = operation_horizon_us.max(1);
        let fast_window_us = (horizon / 5).clamp(15_000_000, 120_000_000);
        let slow_window_us = horizon
            .saturating_mul(6)
            .clamp(1_800_000_000, 14_400_000_000);
        Self {
            operation_horizon_us: horizon,
            fast_window_us,
            slow_window_us,
            decision_cadence_us: (horizon / 120).clamp(1_000_000, 60_000_000),
            max_holding_us: horizon,
            warmup_us: slow_window_us,
            profile_expiry_us: horizon.saturating_mul(2),
            timeout_policy: TimeoutPolicy::CloseAtMaxHolding,
            version: CONTEXT_POLICY_VERSION,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OperationProfile {
    pub policy: ContextWindowPolicy,
    pub target_authority: BarrierAuthority,
    pub stop_authority: BarrierAuthority,
    pub entry_fee_bps: BasisPoints,
    pub exit_fee_bps: BasisPoints,
    pub spread_uncertainty_bps: BasisPoints,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CostReconciliation {
    pub fee_bps: BasisPoints,
    pub spread_uncertainty_bps: BasisPoints,
    pub slippage_bps: Option<BasisPoints>,
    pub impact_bps: Option<BasisPoints>,
    pub timeout_erosion_bps: Option<BasisPoints>,
    pub safety_margin_bps: Option<BasisPoints>,
}

impl CostReconciliation {
    #[must_use]
    pub fn known_conservative_bps(self) -> f64 {
        self.fee_bps + self.spread_uncertainty_bps
    }

    #[must_use]
    pub const fn unavailable_components(self) -> &'static str {
        "slippage,impact,timeout-erosion,safety-margin"
    }
}

impl OperationProfile {
    #[must_use]
    pub fn from_policy(
        policy: ContextWindowPolicy,
        entry_fee_bps: f64,
        exit_fee_bps: f64,
        spread_uncertainty_bps: f64,
    ) -> Self {
        Self {
            policy,
            target_authority: BarrierAuthority::Unavailable,
            stop_authority: BarrierAuthority::Unavailable,
            entry_fee_bps,
            exit_fee_bps,
            spread_uncertainty_bps,
        }
    }

    #[must_use]
    pub fn explicit_cost_bps(self) -> f64 {
        self.entry_fee_bps + self.exit_fee_bps
    }

    #[must_use]
    pub fn cost_reconciliation(self) -> CostReconciliation {
        CostReconciliation {
            fee_bps: self.explicit_cost_bps(),
            spread_uncertainty_bps: self.spread_uncertainty_bps,
            slippage_bps: None,
            impact_bps: None,
            timeout_erosion_bps: None,
            safety_margin_bps: None,
        }
    }

    #[must_use]
    pub fn conservative_cost_bps(self) -> f64 {
        self.explicit_cost_bps() + self.spread_uncertainty_bps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_minute_operation_derives_fast_and_slow_contexts() {
        let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
        assert_eq!(policy.fast_window_us, 120_000_000);
        assert_eq!(policy.slow_window_us, 3_600_000_000);
        assert_eq!(policy.max_holding_us, 600_000_000);
        assert_eq!(policy.warmup_us, 3_600_000_000);
    }

    #[test]
    fn policy_is_bounded_for_short_and_long_operation_horizons() {
        let short = ContextWindowPolicy::from_operation_horizon(1_000_000);
        let long = ContextWindowPolicy::from_operation_horizon(100_000_000_000);
        assert_eq!(short.fast_window_us, 15_000_000);
        assert_eq!(short.slow_window_us, 1_800_000_000);
        assert_eq!(long.fast_window_us, 120_000_000);
        assert_eq!(long.slow_window_us, 14_400_000_000);
    }

    #[test]
    fn costs_are_explicit_and_uncertainty_is_not_hidden_in_fees() {
        let profile = OperationProfile::from_policy(
            ContextWindowPolicy::from_operation_horizon(600_000_000),
            5.0,
            5.0,
            10.0,
        );
        assert_eq!(profile.explicit_cost_bps(), 10.0);
        assert_eq!(profile.conservative_cost_bps(), 20.0);
        let costs = profile.cost_reconciliation();
        assert_eq!(costs.known_conservative_bps(), 20.0);
        assert_eq!(
            costs.unavailable_components(),
            "slippage,impact,timeout-erosion,safety-margin"
        );
    }
}
