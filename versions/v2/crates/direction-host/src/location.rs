//! The range location brake: no long at the top of the recent range and
//! no short at its bottom, unless the move breaks out, and no side after
//! the move already ran far in the usual size of such moves.
//!
//! Definition: with `hi` and `lo` the extreme midpoints of the last
//! `location.window_us` (`W`), `p` the midpoint now and `p0` the midpoint
//! `W` ago, the position is `x = (p - lo) / (hi - lo)` and the run is
//! `u = ln(p / p0) * 10^4 / sigma_W`. `sigma_W` is the usual size of a
//! move over `W` in bps: the standard deviation of one-minute log returns
//! of the closes of the last `location.baseline_us` (as many as there are,
//! at least 30), scaled by `sqrt(W in minutes)`. The position is read only
//! when `(hi - lo) / p * 10^4 >= location.min_range_sigmas * sigma_W`.
//! Under `location.brake` a long is refused when `x > 1 -
//! location.edge_share` and a short when `x < location.edge_share`,
//! unless it breaks out: the volume ratio is at least
//! `location.breakout_volume` and the band the price pushes into on the
//! side's way has pulled orders (refill ratio below zero). A side `d` is
//! also refused when `d * u >= location.max_run_sigmas`. Both thresholds
//! are in units of the market's own volatility, so they scale with it.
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
//! Run: over 155 fusion candidates of 2026-12-13/14 (three runs, about 31
//! episodes), with the usual move read from one-minute closes of up to four
//! hours, those that had run 1.5 or more usual 30-minute moves their way
//! lost 29.7 bps at 15 minutes (1 of 21 right) and 40.7 at 60; the rest
//! -1.2 and -9.3. With the edge rule (no breakout pass), what both keep
//! made +2.9 and +4.1. A minimum range of one usual move read the same
//! candidates as the former 15 bps. In-sample, chosen on that data.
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

/// The usual size in bps of a move over `window_minutes`, from one-minute
/// closes: the standard deviation of their log returns scaled by the
/// square root of the window; `None` under 30 returns.
#[must_use]
pub fn usual_move(closes: &[f64], window_minutes: f64) -> Option<f64> {
    const MIN_RETURNS: usize = 30;
    let returns: Vec<f64> = closes
        .windows(2)
        .map(|pair| (pair[1] / pair[0]).ln() * 10_000.0)
        .filter(|r| r.is_finite())
        .collect();
    if returns.len() < MIN_RETURNS {
        return None;
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let usual = (variance * window_minutes).sqrt();
    (usual > 0.0).then_some(usual)
}

/// What the brake reads at one instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// Place of the price in the recent range, `0` low and `1` high.
    pub position: Option<f64>,
    /// Signed run of the window in usual moves of that length.
    pub run: Option<f64>,
    /// The usual move of the window, in bps.
    pub usual_bps: Option<f64>,
}

impl crate::RollingState {
    /// The place of the midpoint at `now_us` in the last
    /// `location.window_us`; empty while that window or the baseline is not
    /// covered.
    #[must_use]
    pub fn place(&self, now_us: u64, settings: &OperationSnapshot) -> Place {
        let keys = &settings.direction.location;
        let Some(mids) =
            self.grid
                .mids(now_us, keys.window_us, settings.direction.host.min_coverage)
        else {
            return Place::default();
        };
        let minutes = keys.window_us as f64 / 60_000_000.0;
        let closes: Vec<f64> = self
            .bars
            .recent(now_us, keys.baseline_us / 60_000_000)
            .map(|bar| bar.close)
            .collect();
        let (Some(usual), Some(first), Some(price)) =
            (usual_move(&closes, minutes), mids.first(), mids.last())
        else {
            return Place::default();
        };
        let (low, high) = mids
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
                (lo.min(*m), hi.max(*m))
            });
        let run = (price / first).ln() * 10_000.0 / usual;
        Place {
            position: position(*price, low, high, keys.min_range_sigmas * usual),
            run: run.is_finite().then_some(run),
            usual_bps: Some(usual),
        }
    }
}

/// `call`, or no side when it chases the edge of the range or follows a
/// move that already ran far.
#[must_use]
pub(crate) fn chased(
    call: Call,
    place: Place,
    volume_ratio: Option<f64>,
    pressure: Option<PressureRow>,
    settings: &OperationSnapshot,
) -> Call {
    let keys = &settings.direction.location;
    let (Call::Side { direction, .. }, true) = (call, keys.brake) else {
        return call;
    };
    let d = match direction {
        Direction::Up => 1,
        Direction::Down => -1,
    };
    if place
        .run
        .is_some_and(|run| d as f64 * run >= keys.max_run_sigmas)
    {
        return Call::NoTrade(NoCall::ChasesEdge);
    }
    let Some(x) = place.position else {
        return call;
    };
    let at_edge = match direction {
        Direction::Up => x > 1.0 - keys.edge_share,
        Direction::Down => x < keys.edge_share,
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
