//! What the local channel changes in a candidate: its levels and its role.
//!
//! Definition, for a candidate of `side` at `mid` with fused strength `s`:
//! - Rebound: the channel is intact, the moment calm, and the mid sits in
//!   the edge band behind the side (the low band for a long). The level
//!   ahead is the far edge less its band; when `s >=
//!   channel.breakout_strength` the far edge is giving way and only a zone
//!   beyond it still caps the target. The level behind is the near edge
//!   less its band, so the stop lies outside the channel.
//! - Breakout: the channel broke toward the side. The level ahead is the
//!   nearer of the zone ahead and the outer channel's far edge.
//! - None otherwise, including a squeeze, a hot moment and a break
//!   against the side: the zones stand as they are.
//!
//! Units: distances in bps of the mid, as `Around`.
//! Source and validation: OpenSpec `channel-aware-entry`.
use v2_entry_signals::pieces::ChannelAt;
use v2_entry_signals::{ChannelState, Direction, Hot};
use v2_operation_settings::ChannelSettings;

use crate::Around;

/// What a candidate is to the channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChannelRole {
    None,
    /// From the edge behind the side toward the far edge.
    Rebound,
    /// With a break of the channel, toward the outer channel.
    Breakout,
}

impl ChannelRole {
    /// The role as one word, for a record.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Rebound => "rebound",
            Self::Breakout => "breakout",
        }
    }
}

/// The levels a candidate is placed with and what it is to the channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelPlan {
    pub around: Around,
    pub role: ChannelRole,
    /// The moment was a scheduled open or close or a volatility burst.
    pub hot: bool,
}

fn bps(from: f64, to: f64) -> f64 {
    (to - from).abs() / from * 10_000.0
}

/// The plan of a candidate of `side` at `mid` under `keys`.
#[must_use]
pub fn channel_plan(
    side: Direction,
    mid: f64,
    channel: Option<ChannelAt>,
    strength: f64,
    zones: Around,
    keys: &ChannelSettings,
) -> ChannelPlan {
    let unchanged = |hot| ChannelPlan {
        around: zones,
        role: ChannelRole::None,
        hot,
    };
    let Some(at) = channel.filter(|_| keys.enabled) else {
        return unchanged(false);
    };
    let reading = at.reading;
    let hot = reading.hot != Hot::Calm;
    if hot || !(mid.is_finite() && mid > 0.0) {
        return unchanged(hot);
    }
    match reading.state {
        ChannelState::Intact(channel) => {
            let band = channel.band();
            let (low, high) = (channel.edges.low, channel.edges.high);
            let (at_edge, far, outside) = match side {
                Direction::Up => (mid <= low + band, high - band, low - band),
                Direction::Down => (mid >= high - band, low + band, high + band),
            };
            if !at_edge {
                return unchanged(false);
            }
            let far_bps = bps(mid, far);
            let ahead_bps = if strength >= keys.breakout_strength {
                zones.ahead_bps.filter(|zone| *zone > far_bps)
            } else {
                Some(far_bps)
            };
            let around = Around {
                ahead_bps,
                behind_bps: Some(bps(mid, outside)),
            };
            ChannelPlan {
                around,
                role: ChannelRole::Rebound,
                hot,
            }
        }
        ChannelState::Broken { side: broke, .. } if broke == side => {
            let edge = match side {
                Direction::Up => reading.outer.high,
                Direction::Down => reading.outer.low,
            };
            let beyond = (edge - mid) * side.sign() > 0.0;
            let outer = beyond.then(|| bps(mid, edge));
            let ahead_bps = match (zones.ahead_bps, outer) {
                (Some(zone), Some(outer)) => Some(zone.min(outer)),
                (zone, outer) => zone.or(outer),
            };
            let around = Around { ahead_bps, ..zones };
            ChannelPlan {
                around,
                role: ChannelRole::Breakout,
                hot,
            }
        }
        _ => unchanged(false),
    }
}

#[cfg(test)]
#[path = "channel_plan_spec.rs"]
mod spec;
