//! Whether the zone ahead of a candidate still stands as a wall.
//!
//! Definition: under `structure.pass_spent_walls`, the zone ahead of side
//! `d` (+1 long, -1 short) is dropped from the target, which then falls
//! back to the volatility target, when the push on the band the price is
//! visiting comes from `d` and either
//! 1. its refill ratio is below zero: the resting orders are being pulled
//!    under the push, or
//! 2. `pushed_quote >= structure.pass_energy x depth_quote`: the push has
//!    already traded more than the band holds, or
//! 3. the move state reads `continues` toward `d` and
//!    `depth_quote / push_rate <= structure.pass_seconds`: at its rate the
//!    push would trade the band's depth within that many seconds.
//! Source: liquidity that is withdrawn under aggressive flow does not hold
//! the price (Bouchaud, Bonart, Donier and Gould, 2018, "Trades, quotes and
//! prices", ch. 18, on the latent order book); a level breaks when the
//! flow into it exceeds its depth (Kyle, 1985, on price impact per unit of
//! order flow).
//! Hypothesis: on 2026-12-14 01:56–01:58 four shorts at 47 685–47 695 were
//! refused because a floor a few bps below left no room; the floors were
//! being pulled (refill -0.9 to -6.7) and the price went 35–43 bps lower
//! within 15 minutes.
//! Validation: the shadow run with the key on against the same market
//! without it; the threshold is a proposal, not fitted.
use v2_entry_signals::Direction;
use v2_operation_settings::StructureSettings;

use crate::Around;
use crate::record::Instant;

/// The zones around a candidate of `direction` at `instant`, without the
/// one ahead when the push toward it has spent it.
#[must_use]
pub fn around(direction: Direction, instant: &Instant, keys: &StructureSettings) -> Around {
    let mut zones = Around::of(direction, instant.ceiling_bps, instant.floor_bps);
    let going = instant.continues == Some(direction);
    if keys.pass_spent_walls && spent(direction, instant.push, keys, going) {
        zones.ahead_bps = None;
    }
    zones
}

/// Whether `push` comes from `direction` and pulls, outweighs or, with
/// the move `going` on, will soon trade through the band.
#[must_use]
pub fn spent(
    direction: Direction,
    push: Option<v2_direction_host::PressureRow>,
    keys: &StructureSettings,
    going: bool,
) -> bool {
    let Some(row) = push else { return false };
    let from = match direction {
        Direction::Up => 1,
        Direction::Down => -1,
    };
    if row.from != from {
        return false;
    }
    let pulled = row.refill_ratio.is_some_and(|ratio| ratio < 0.0);
    let outweighed = row
        .depth_quote
        .is_some_and(|depth| depth > 0.0 && row.pushed_quote >= keys.pass_energy * depth);
    let soon = going
        && row.push_rate > 0.0
        && row
            .depth_quote
            .is_some_and(|depth| depth / row.push_rate <= keys.pass_seconds);
    pulled || outweighed || soon
}

#[cfg(test)]
#[path = "walls_spec.rs"]
mod spec;
