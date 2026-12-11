//! Stop and target of a candidate from the structure of the day.
//!
//! Definition: the volatility barriers of `barriers::place` are the
//! frame; the zone map moves them inside it.
//! `target = min(volatility target, zone ahead)`: at the nearest opposing
//! zone when it is nearer than the volatility target, never beyond it.
//! `stop = zone behind + structure.zone_buffer_bps` when that lies inside
//! `[barriers.stop_min_bps, barriers.stop_max_bps]`: just beyond the
//! nearest supporting zone; otherwise the volatility stop.
//! One refusal: `target < barriers.target_cost_multiple x cost`, the
//! opposing zone is nearer than the room the costs need (`ZoneTooClose`).
//! Reward to risk, `(target - cost) / (stop + cost)`, refuses nothing
//! here: every placed candidate is recorded and followed with its ratio,
//! and the chain opens a simulated position only from
//! `structure.min_reward_risk_to_open` on.
//! Units: basis points from the midpoint; the ratio has none.
//! Rationale: a stop behind a level that held is hit only if the level
//! breaks, and a target in front of a level that held is reached before
//! the level has to break; Osler (2003), Journal of Finance 58(5), on
//! stops and take-profits clustering at support and resistance. A ratio
//! `r` needs a hit rate of `1 / (1 + r)` not to lose; the buffer and the
//! minimum to open are hypotheses. Validation: outcomes of the
//! recorded candidates against the clock control placed by the same rule.
use v2_operation_settings::{BarrierSettings, StructureSettings};
use v2_runtime_core::BasisPoints;

use crate::Barriers;

/// Why structure left no barriers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoPlace {
    /// The volatility was not a usable number.
    NoVolatility,
    /// The opposing zone is nearer than the room the costs need.
    ZoneTooClose,
}

/// Distances to the nearest zone in front of a side and behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Around {
    pub ahead_bps: Option<BasisPoints>,
    pub behind_bps: Option<BasisPoints>,
}

impl Around {
    /// The zones around a candidate of `side`: the ceiling is ahead of a
    /// long and behind a short.
    #[must_use]
    pub const fn of(
        side: v2_entry_signals::Direction,
        ceiling_bps: Option<BasisPoints>,
        floor_bps: Option<BasisPoints>,
    ) -> Self {
        match side {
            v2_entry_signals::Direction::Up => Self {
                ahead_bps: ceiling_bps,
                behind_bps: floor_bps,
            },
            v2_entry_signals::Direction::Down => Self {
                ahead_bps: floor_bps,
                behind_bps: ceiling_bps,
            },
        }
    }
}

/// The barriers of a candidate with `sigma_bps` of volatility.
pub fn place_on_structure(
    sigma_bps: BasisPoints,
    zones: Around,
    round_trip_cost_bps: BasisPoints,
    barriers: &BarrierSettings,
    structure: &StructureSettings,
) -> Result<Barriers, NoPlace> {
    // The frame: the volatility barriers with no zone in the way.
    let frame = crate::place(sigma_bps, None, round_trip_cost_bps, barriers)
        .ok_or(NoPlace::NoVolatility)?;
    let target_bps = zones
        .ahead_bps
        .map_or(frame.target_bps, |zone| frame.target_bps.min(zone));
    let behind = zones
        .behind_bps
        .map(|zone| zone + structure.zone_buffer_bps)
        .filter(|stop| (barriers.stop_min_bps..=barriers.stop_max_bps).contains(stop));
    let placed = Barriers {
        target_bps,
        stop_bps: behind.unwrap_or(frame.stop_bps),
        sigma_bps,
    };
    let room = barriers.target_cost_multiple * round_trip_cost_bps;
    if !(placed.target_bps >= room) {
        return Err(NoPlace::ZoneTooClose);
    }
    Ok(placed)
}

/// Reward to risk of `barriers` after `cost_bps`.
#[must_use]
pub fn reward_risk(barriers: &Barriers, cost_bps: BasisPoints) -> f64 {
    (barriers.target_bps - cost_bps) / (barriers.stop_bps + cost_bps)
}

#[cfg(test)]
#[path = "structure_spec.rs"]
mod spec;
