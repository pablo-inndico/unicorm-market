//! Liquidity resiliency, ported from V1.
//!
//! Definition: how much of the depth and of the spread the book has
//! recovered since its most recent liquidity shock.
//! Formula, as in V1: a shock is a pair of adjacent observations where the
//! depth fell by at least `depth_drop` of its earlier value or the spread
//! rose by at least `spread_rise_bps`. For the last shock, `depth_recovery
//! = clamp((now - shocked) / (before - shocked), 0, 1)` and
//! `spread_recovery = clamp((shocked - now) / (shocked - before), 0, 1)`,
//! each only when its denominator is positive; the gauge is their mean.
//! Units: base depth and basis points in, fraction in `[0, 1]` out.
//! Source: V1 formula with a fixed reliability of 0.65. Resiliency as a
//! dimension of liquidity is Kyle (1985), Econometrica 53(6).
//! Honest status: the 0.35 and 2 bps gates are V1 constants without a
//! derivation, kept as keys of `gauge_liquidity_resiliency`. It has no
//! side, so it is a gauge and not a piece. Nothing is validated.
use crate::units::{BaseQuantity, BasisPoints};
use v2_operation_settings::LiquidityResiliencyGaugeSettings;

use crate::pieces::Measured;

/// Depth and spread of the book at one observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookState {
    pub depth_base: BaseQuantity,
    pub spread_bps: BasisPoints,
}

/// The recovery since the last shock among `states`, ordered oldest to
/// newest. Warming up while there is no shock or nothing after it.
pub fn liquidity_resiliency(
    states: &[BookState],
    keys: &LiquidityResiliencyGaugeSettings,
) -> Measured<f64> {
    let usable = |state: &BookState| {
        state.depth_base.is_finite() && state.depth_base >= 0.0 && state.spread_bps.is_finite()
    };
    if !states.iter().all(usable) {
        return Measured::Invalid;
    }
    let is_shock = |pair: &[BookState]| {
        let (before, after) = (pair[0], pair[1]);
        let dropped = before.depth_base > 0.0
            && (before.depth_base - after.depth_base) / before.depth_base >= keys.depth_drop;
        dropped || after.spread_bps - before.spread_bps >= keys.spread_rise_bps
    };
    let Some(at) = states.windows(2).rposition(is_shock) else {
        return Measured::WarmingUp;
    };
    let (before, shocked) = (states[at], states[at + 1]);
    let Some(now) = states.get(at + 2..).and_then(<[BookState]>::last) else {
        return Measured::WarmingUp;
    };
    let recovered = |gained: f64, lost: f64| (lost > 0.0).then(|| (gained / lost).clamp(0.0, 1.0));
    let depth = recovered(
        now.depth_base - shocked.depth_base,
        before.depth_base - shocked.depth_base,
    );
    let spread = recovered(
        shocked.spread_bps - now.spread_bps,
        shocked.spread_bps - before.spread_bps,
    );
    match (depth, spread) {
        (Some(depth), Some(spread)) => Measured::Ready((depth + spread) / 2.0),
        (Some(one), None) | (None, Some(one)) => Measured::Ready(one),
        (None, None) => Measured::WarmingUp,
    }
}

#[cfg(test)]
mod spec {
    use super::*;

    fn state(depth_base: f64, spread_bps: f64) -> BookState {
        BookState {
            depth_base,
            spread_bps,
        }
    }

    fn gauge(states: &[BookState]) -> Measured<f64> {
        liquidity_resiliency(states, &LiquidityResiliencyGaugeSettings::default())
    }

    #[test]
    fn the_v1_reference_case_recovers_seventy_percent() {
        // depth (16 - 8) / (20 - 8), spread (5 - 2) / (5 - 1); mean 0.708333
        let Measured::Ready(score) = gauge(&[state(20.0, 1.0), state(8.0, 5.0), state(16.0, 2.0)])
        else {
            panic!("no reading");
        };
        assert!((score - 0.708_333_333_333).abs() < 1e-9);
    }

    #[test]
    fn only_the_last_shock_counts_and_recovery_is_bounded() {
        let states = [
            state(20.0, 1.0),
            state(5.0, 1.0),
            state(20.0, 1.0),
            state(10.0, 1.0),
            state(40.0, 1.0),
        ];
        assert_eq!(gauge(&states), Measured::Ready(1.0));
        let worse = [state(20.0, 1.0), state(10.0, 1.0), state(8.0, 1.5)];
        assert_eq!(gauge(&worse), Measured::Ready(0.0));
    }

    #[test]
    fn no_shock_or_nothing_after_it_is_warming_up() {
        assert_eq!(
            gauge(&[state(20.0, 1.0), state(19.0, 1.2)]),
            Measured::WarmingUp
        );
        assert_eq!(
            gauge(&[state(20.0, 1.0), state(8.0, 5.0)]),
            Measured::WarmingUp
        );
        assert_eq!(gauge(&[]), Measured::WarmingUp);
    }

    #[test]
    fn a_negative_or_non_finite_observation_is_invalid() {
        assert_eq!(
            gauge(&[state(-1.0, 1.0), state(8.0, 5.0)]),
            Measured::Invalid
        );
        assert_eq!(gauge(&[state(1.0, f64::NAN)]), Measured::Invalid);
    }
}
