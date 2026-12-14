//! The range location brake: no long at the top of the recent range and
//! no short at its bottom, unless the move breaks out.
//!
//! Definition: with `hi` and `lo` the extreme midpoints of the last
//! `location.window_us` and `p` the midpoint now, the position is
//! `x = (p - lo) / (hi - lo)`, read only when `(hi - lo) / p * 10^4 >=
//! location.min_range_bps`. Under `location.brake` a long is refused when
//! `x > 1 - location.edge_share` and a short when `x < location.edge_share`,
//! unless it breaks out: the volume ratio is at least
//! `location.breakout_volume` and the band the price pushes into on the
//! side's way has pulled orders (refill ratio below zero).
//! Sources: short-horizon reversal of returns (Lehmann, 1990, "Fads,
//! martingales, and market efficiency"; Jegadeesh, 1990); breakouts carry
//! on only with volume (Lo, Mamaysky and Wang, 2000, "Foundations of
//! technical analysis").
//! Hypothesis: on 2026-12-13/14 the fusion named 27 of 40 longs in the top
//! fifth of the 30-minute range and 35 of 56 shorts in its bottom fifth;
//! from the top fifth the price ended 30 minutes later -17.9 bps on
//! average, from the bottom fifth +6.4 bps. Chasing the edge lost.
//! Validation: the shadow run with the key on against the same market
//! without it. The values were read from that one night: in-sample.
use v2_entry_signals::Direction;
use v2_operation_settings::OperationSnapshot;

use crate::plain::PressureRow;
use crate::{Call, NoCall};

/// Where `price` sits in `[low, high]`, or `None` when the range is
/// narrower than `min_range_bps`.
#[must_use]
pub fn position(price: f64, low: f64, high: f64, min_range_bps: f64) -> Option<f64> {
    let width = high - low;
    if !(width > 0.0) || width / price * 10_000.0 < min_range_bps {
        return None;
    }
    Some(((price - low) / width).clamp(0.0, 1.0))
}

impl crate::RollingState {
    /// The position of the midpoint at `now_us` in the range of the last
    /// `location.window_us`; `None` while that window is not covered.
    #[must_use]
    pub fn range_position(&self, now_us: u64, settings: &OperationSnapshot) -> Option<f64> {
        let keys = &settings.direction.location;
        let mids = self
            .grid
            .mids(now_us, keys.window_us, settings.direction.host.min_coverage)?;
        let price = *mids.last()?;
        let (low, high) = mids
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
                (lo.min(*m), hi.max(*m))
            });
        position(price, low, high, keys.min_range_bps)
    }
}

/// `call`, or no side when it chases the edge of the range.
#[must_use]
pub(crate) fn chased(
    call: Call,
    position: Option<f64>,
    volume_ratio: Option<f64>,
    pressure: Option<PressureRow>,
    settings: &OperationSnapshot,
) -> Call {
    let keys = &settings.direction.location;
    let (Call::Side { direction, .. }, Some(x), true) = (call, position, keys.brake) else {
        return call;
    };
    let (at_edge, d) = match direction {
        Direction::Up => (x > 1.0 - keys.edge_share, 1),
        Direction::Down => (x < keys.edge_share, -1),
    };
    let pulled = pressure
        .is_some_and(|row| row.from == d && row.refill_ratio.is_some_and(|ratio| ratio < 0.0));
    let breakout = pulled && volume_ratio.is_some_and(|v| v >= keys.breakout_volume);
    if at_edge && !breakout {
        Call::NoTrade(NoCall::ChasesEdge)
    } else {
        call
    }
}

#[cfg(test)]
#[path = "location_spec.rs"]
mod spec;
