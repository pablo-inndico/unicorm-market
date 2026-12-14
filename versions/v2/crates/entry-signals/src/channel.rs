//! The local channel: the range price has swung across over the thesis
//! window, whether it still holds, and whether the moment is calm.
//!
//! Definition: over the last `W` of 1-step mids, `H = max`, `L = min` and
//! the width `R = (H - L) / L x 10^4` bps. The edge band is
//! `max(edge_fraction x R, min_edge_bps)`. A touch of the low edge is a
//! mid inside its band, counted again only after a crossing of the
//! midline `(H + L) / 2`; the high edge is symmetric. The channel is:
//! - broken when the channel of the `W` that ended `break_lookback_us`
//!   ago was a channel and the newest mid lies beyond its band;
//! - no channel when `R < min_width_bps` or an edge has fewer than
//!   `min_touches` touches;
//! - squeezed when `R` is at most `squeeze_ratio` of the width of the
//!   `W` before it;
//! - intact otherwise.
//!
//! A window that leans is read along its line (`channel_line`): the
//! high, low, touches and midline above are those of the mids moved along
//! the line to the newest step, so the edges stand where the line is now,
//! and the channel of a moment ago is carried along its slope to now
//! before a break is judged. A flat window is read as it is.
//!
//! The outer channel is the high and low over `outer_windows x W`. The
//! moment is hot inside a scheduled UTC window, or when the volatility of
//! 1-step log returns over the last 60 s is at least `burst_ratio` times
//! that over the outer window.
//! Units: prices in quote per base, widths and bands in bps of the low,
//! times in exchange microseconds.
//! Source: range-bound reversion from inventory-driven liquidity
//! provision; a narrowing range before a break is the volatility
//! contraction that precedes expansion (Bollinger, 2001, "Bollinger on
//! Bollinger Bands", on the squeeze). Every threshold is a hypothesis
//! parameter of `channel`; validation is in OpenSpec `channel-aware-entry`.
use v2_operation_settings::ChannelSettings;

use crate::Direction;
use crate::channel_line::straighten;

/// The mids a channel is read from, oldest first, one per grid step.
#[derive(Clone, Copy, Debug)]
pub struct ChannelInput<'a> {
    pub mids: &'a [f64],
    pub step_us: u64,
    /// Exchange time of the newest mid.
    pub now_us: u64,
}

/// A high and a low.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    pub low: f64,
    pub high: f64,
}

/// A range with enough width and touches to be a channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Channel {
    pub edges: Edges,
    pub width_bps: f64,
    /// Half-open band inside each edge where a mid touches it, in bps.
    pub band_bps: f64,
    pub low_touches: usize,
    pub high_touches: usize,
    /// The side the window leans to; `None` when flat.
    pub lean: Option<Direction>,
    /// Price per step the edges move along; zero when flat.
    pub slope: f64,
}

impl Channel {
    /// The edge band in price.
    #[must_use]
    pub fn band(&self) -> f64 {
        self.band_bps * self.edges.low / 10_000.0
    }
}

/// Why the window is no channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoChannel {
    TooNarrow,
    TooFewTouches,
}

/// What the window says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChannelState {
    None(NoChannel),
    Intact(Channel),
    /// Narrowed against the window before: a break is near; not faded.
    Squeezed(Channel),
    /// The newest mid left the channel of a moment ago toward `side`.
    Broken {
        side: Direction,
        from: Channel,
    },
}

/// Whether the moment is calm enough to fade an edge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hot {
    Calm,
    /// Inside a scheduled window of the open or close.
    Scheduled,
    /// Short volatility jumped against the outer window's.
    Burst,
}

/// The channel at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelReading {
    pub state: ChannelState,
    pub outer: Edges,
    /// The side the outer window leans to; `None` when flat.
    pub outer_lean: Option<Direction>,
    pub hot: Hot,
}

impl ChannelReading {
    /// The rebound vote at `mid`: toward the far edge when the mid sits in
    /// an edge band of an intact channel in a calm moment, with strength
    /// `1 - 1 / touches` of that edge; zero otherwise. A channel that
    /// leans is not faded at either edge, and no edge is faded against the
    /// lean of the outer window: replayed on the recorded mids of
    /// 2026-12-13, every rebound inside a leaning ten-minute channel went
    /// against its vote (OpenSpec `steady-direction-signals`). Positive is
    /// up.
    #[must_use]
    pub fn edge_vote(&self, mid: f64) -> f64 {
        let ChannelState::Intact(channel) = self.state else {
            return 0.0;
        };
        if self.hot != Hot::Calm || channel.lean.is_some() {
            return 0.0;
        }
        let strength = |touches: usize| 1.0 - 1.0 / touches.max(1) as f64;
        let band = channel.band();
        let against = |side| self.outer_lean == Some(side);
        if mid <= channel.edges.low + band && !against(Direction::Down) {
            strength(channel.low_touches)
        } else if mid >= channel.edges.high - band && !against(Direction::Up) {
            -strength(channel.high_touches)
        } else {
            0.0
        }
    }
}

fn edges(mids: &[f64]) -> Edges {
    let low = mids.iter().copied().fold(f64::INFINITY, f64::min);
    let high = mids.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Edges { low, high }
}

fn width_bps(edges: Edges) -> f64 {
    (edges.high - edges.low) / edges.low * 10_000.0
}

/// The window as a channel, or why it is none.
fn shape(mids: &[f64], keys: &ChannelSettings) -> Result<Channel, NoChannel> {
    let line = straighten(mids);
    let mids = line.mids.as_slice();
    let edges = edges(mids);
    let width_bps = width_bps(edges);
    if !(width_bps >= keys.min_width_bps) {
        return Err(NoChannel::TooNarrow);
    }
    let band_bps = (keys.edge_fraction * width_bps).max(keys.min_edge_bps);
    let band = band_bps * edges.low / 10_000.0;
    let middle = (edges.low + edges.high) / 2.0;
    let (mut low_touches, mut high_touches) = (0, 0);
    let (mut low_armed, mut high_armed) = (true, true);
    for &mid in mids {
        if low_armed && mid <= edges.low + band {
            low_touches += 1;
            low_armed = false;
        }
        if high_armed && mid >= edges.high - band {
            high_touches += 1;
            high_armed = false;
        }
        low_armed |= mid > middle;
        high_armed |= mid < middle;
    }
    if low_touches.min(high_touches) < keys.min_touches {
        return Err(NoChannel::TooFewTouches);
    }
    Ok(Channel {
        edges,
        width_bps,
        band_bps,
        low_touches,
        high_touches,
        lean: line.lean(),
        slope: line.slope,
    })
}

/// Standard deviation of the log returns of `mids`.
fn return_sigma(mids: &[f64]) -> f64 {
    let returns: Vec<f64> = mids
        .windows(2)
        .map(|pair| (pair[1] / pair[0]).ln())
        .collect();
    let count = returns.len().max(1) as f64;
    let mean = returns.iter().sum::<f64>() / count;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / count;
    variance.sqrt()
}

fn hot(input: &ChannelInput<'_>, outer: &[f64], keys: &ChannelSettings) -> Hot {
    let minute = u32::try_from((input.now_us / 60_000_000) % 1_440).unwrap_or(0);
    if keys.scheduled_hot(minute) {
        return Hot::Scheduled;
    }
    let minute_steps = usize::try_from(60_000_000 / input.step_us.max(1)).unwrap_or(1);
    let recent = &outer[outer.len().saturating_sub(minute_steps + 1)..];
    let long = return_sigma(outer);
    if long > 0.0 && return_sigma(recent) >= keys.burst_ratio * long {
        Hot::Burst
    } else {
        Hot::Calm
    }
}

/// The channel of `input` over windows of `window_us` under `keys`;
/// `None` until the outer window is covered or when a mid is not a
/// positive number.
#[must_use]
pub fn channel(
    input: &ChannelInput<'_>,
    window_us: u64,
    keys: &ChannelSettings,
) -> Option<ChannelReading> {
    let step = input.step_us.max(1);
    let window = usize::try_from(window_us / step).ok().filter(|w| *w > 1)?;
    let lookback = usize::try_from(keys.break_lookback_us / step).ok()?;
    let outer_len = window.checked_mul(keys.outer_windows)?;
    let mids = input.mids;
    if mids.len() < outer_len.max(2 * window).max(window + lookback) {
        return None;
    }
    if mids.iter().any(|mid| !(mid.is_finite() && *mid > 0.0)) {
        return None;
    }
    let end = mids.len();
    let outer = &mids[end - outer_len..];
    let newest = mids[end - 1];
    let reading = |state| ChannelReading {
        state,
        outer: edges(outer),
        outer_lean: straighten(outer).lean(),
        hot: hot(input, outer, keys),
    };
    if let Ok(from) = shape(&mids[end - lookback - window..end - lookback], keys) {
        let band = from.band();
        // The channel of a moment ago, carried along its line to now.
        let carried = from.slope * lookback as f64;
        let side = if newest > from.edges.high + carried + band {
            Some(Direction::Up)
        } else if newest < from.edges.low + carried - band {
            Some(Direction::Down)
        } else {
            None
        };
        if let Some(side) = side {
            return Some(reading(ChannelState::Broken { side, from }));
        }
    }
    let state = match shape(&mids[end - window..], keys) {
        Err(why) => ChannelState::None(why),
        Ok(channel) => {
            let before = straighten(&mids[end - 2 * window..end - window]);
            let before = width_bps(edges(&before.mids));
            if channel.width_bps <= keys.squeeze_ratio * before {
                ChannelState::Squeezed(channel)
            } else {
                ChannelState::Intact(channel)
            }
        }
    };
    Some(reading(state))
}

#[cfg(test)]
#[path = "channel_spec.rs"]
mod spec;
