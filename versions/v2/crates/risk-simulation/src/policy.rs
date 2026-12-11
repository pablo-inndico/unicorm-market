//! The thresholds of the entry decision as one immutable value.
//!
//! The simulation does not read settings: whoever composes it builds the
//! policy once from the accepted settings and passes it with every
//! candidate, so no threshold can change inside a decision.
use v2_runtime_core::{BasisPoints, DurationMicros, Ratio};

/// Thresholds Entry Risk is asked with for one candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntryPolicy {
    /// Age of the book after which it is stale.
    pub stale_after_us: DurationMicros,
    /// Widest spread at which an entry is allowed.
    pub max_spread_bps: BasisPoints,
    /// Smallest expected net utility that is material.
    pub minimum_expected_utility_bps: BasisPoints,
    /// How many times the uncertainty the expected utility must clear.
    pub uncertainty_lambda: Ratio,
    /// Assumed liquidation distance of the position.
    pub liquidation_distance_bps: BasisPoints,
    /// Stop distances the liquidation must stay away.
    pub liquidation_floor_multiple: Ratio,
    pub max_concurrent_positions: u32,
}

impl EntryPolicy {
    /// The thresholds the simulation has always used.
    pub const REFERENCE: Self = Self {
        stale_after_us: 3_000_000,
        max_spread_bps: 10.0,
        minimum_expected_utility_bps: 0.5,
        uncertainty_lambda: 1.0,
        liquidation_distance_bps: crate::trade::LIQUIDATION_DISTANCE_BPS,
        liquidation_floor_multiple: crate::trade::TIER0.liquidation_floor_multiple,
        max_concurrent_positions: 1,
    };
}

/// How long a position is held and how long its protection may take.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HoldPolicy {
    /// Time after the open at which the position is closed.
    pub horizon_us: DurationMicros,
    /// Time the venue may take to confirm the protective stop.
    pub confirmation_deadline_us: DurationMicros,
}

impl HoldPolicy {
    /// The values the simulation has always used: ten minutes and two
    /// seconds.
    pub const REFERENCE: Self = Self {
        horizon_us: crate::trade::HORIZON_US,
        confirmation_deadline_us: crate::trade::TIER0.confirmation_deadline_us,
    };
}
