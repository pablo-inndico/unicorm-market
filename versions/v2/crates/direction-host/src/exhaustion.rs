//! The exhaustion brake: no side into a move that has spent itself.
//!
//! Definition: under `exhaustion.brake`, a side `d` (+1 up, -1 down) is
//! refused when, at once,
//! 1. the move is stretched: `d * r / sigma >= exhaustion.min_stretch`,
//!    where `r` is the log return of the midpoint over the last
//!    `ladder.risk_slow_us` in bps and `sigma` the standard deviation of
//!    such returns over `exhaustion.baseline_us` (one-second returns scaled
//!    by the square root of the steps in the window);
//! 2. forced flow drives it: `d * (buy - sell) / (buy + sell)` of the
//!    liquidated notional is at least `exhaustion.min_forced_share`;
//! 3. nothing holds ahead: the zone map has no zone on side `d`, or the
//!    band the price pushes into that way has a refill ratio below zero.
//! Sources: liquidation cascades overshoot and revert once the forced
//! orders are filled (Brunnermeier and Pedersen, 2009, "Market liquidity
//! and funding liquidity"); price moves through a withdrawn book are
//! transient (Bouchaud, Bonart, Donier and Gould, 2018, ch. 18).
//! Hypothesis: on 2026-12-14 00:02 the fusion named long at 47 978 after
//! +48 bps in a minute (about ten typical minutes), with shorts liquidated
//! and no ceiling left; the price fell 25 bps. The three together, not
//! any one, mark that state.
//! Validation: the shadow run with the key on against the same market
//! without it; the thresholds were set before that run.
use v2_entry_signals::{Direction, ZoneMap};
use v2_operation_settings::OperationSnapshot;

use crate::plain::PressureRow;
use crate::{Call, NoCall};

/// What the brake reads at one instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    /// `r / sigma`, signed.
    pub stretch: Option<f64>,
    /// `(buy - sell) / (buy + sell)` of the liquidated notional.
    pub forced: Option<f64>,
}

/// The standard deviation of the return over `steps` one-step returns,
/// in bps, from the one-step mids of the baseline window.
#[must_use]
pub fn sigma(mids: &[f64], steps: usize) -> Option<f64> {
    let returns: Vec<f64> = mids
        .windows(2)
        .map(|pair| (pair[1] / pair[0]).ln() * 10_000.0)
        .filter(|r| r.is_finite())
        .collect();
    if returns.len() < 2 {
        return None;
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let sigma = (variance * steps as f64).sqrt();
    (sigma > 0.0).then_some(sigma)
}

impl crate::RollingState {
    /// `r / sigma` at `now_us`; `None` while the baseline is not covered.
    #[must_use]
    pub fn stretch(&self, now_us: u64, settings: &OperationSnapshot) -> Option<f64> {
        let window_us = settings.direction.ladder.risk_slow_us;
        let keys = &settings.direction.exhaustion;
        let step_us = settings.direction.host.grid_step_us.max(1);
        let steps = usize::try_from(window_us / step_us).ok()?;
        let mids = self.grid.mids(
            now_us,
            keys.baseline_us,
            settings.direction.host.min_coverage,
        )?;
        let (last, _) = self.approach(now_us, window_us)?;
        Some(last / sigma(&mids, steps)?)
    }
}

/// `call`, or no side when the move it follows has spent itself.
#[must_use]
pub(crate) fn spent(
    call: Call,
    read: Spent,
    zones: Option<&ZoneMap>,
    pressure: Option<PressureRow>,
    settings: &OperationSnapshot,
) -> Call {
    let keys = &settings.direction.exhaustion;
    let Call::Side { direction, .. } = call else {
        return call;
    };
    let d = match direction {
        Direction::Up => 1.0,
        Direction::Down => -1.0,
    };
    let stretched = read.stretch.is_some_and(|z| d * z >= keys.min_stretch);
    let forced = read.forced.is_some_and(|f| d * f >= keys.min_forced_share);
    let ahead = zones.and_then(|map| match direction {
        Direction::Up => map.ceiling(),
        Direction::Down => map.floor(),
    });
    let draining = pressure.is_some_and(|row| {
        row.from as f64 == d && row.refill_ratio.is_some_and(|ratio| ratio < 0.0)
    });
    if keys.brake && stretched && forced && (ahead.is_none() || draining) {
        Call::NoTrade(NoCall::MoveSpent)
    } else {
        call
    }
}

#[cfg(test)]
#[path = "exhaustion_spec.rs"]
mod spec;
