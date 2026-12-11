//! Book fragility, ported from V1 (a "displayed-liquidity proxy" there).
//!
//! Definition: how thin, wide and fleeting the displayed book is.
//! Formula, as in V1: `depth_stress = 1 - depth / max(depth of the
//! window)`, `spread_stress = clamp(spread / spread_scale, 0, 1)`,
//! `ephemeral = 1 - mean(bid persistence, ask persistence)` and, when a
//! resiliency reading exists, `1 - recovery`; the gauge is the plain mean
//! of the three or four terms.
//! Units: base depth, basis points and fractions in, fraction in `[0, 1]`
//! out.
//! Source: V1 formula; no published estimator.
//! Honest status: only displayed liquidity is seen, the terms are averaged
//! with equal weight without a derivation, and the 6 bps scale is a V1
//! constant kept as a key of `gauge_book_fragility`. V1 took the maximum
//! depth over its last 512 events; here the host states it. It has no
//! side, so it is a gauge and not a piece. Nothing is validated.
use crate::units::{BaseQuantity, BasisPoints, Fraction};
use v2_operation_settings::BookFragilityGaugeSettings;

use crate::pieces::Measured;

/// What the fragility gauge reads at one observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FragilityReading {
    pub depth_base: BaseQuantity,
    /// Largest depth of the lookback window, in base units.
    pub max_depth_base: BaseQuantity,
    pub spread_bps: BasisPoints,
    /// Persistence of each side, a fraction as `liquidity_persistence` states it.
    pub bid_persistence: Fraction,
    pub ask_persistence: Fraction,
    /// Recovery from `liquidity_resiliency`, when there is one.
    pub recovery: Option<Fraction>,
}

/// The fragility of the displayed book, in `[0, 1]`.
pub fn book_fragility(
    reading: FragilityReading,
    keys: &BookFragilityGaugeSettings,
) -> Measured<f64> {
    let fraction = |value: f64| (0.0..=1.0).contains(&value);
    let depth_ok = reading.depth_base >= 0.0
        && reading.max_depth_base > 0.0
        && reading.depth_base <= reading.max_depth_base
        && reading.max_depth_base.is_finite();
    let rest_ok = reading.spread_bps.is_finite()
        && reading.spread_bps >= 0.0
        && fraction(reading.bid_persistence)
        && fraction(reading.ask_persistence)
        && reading.recovery.is_none_or(fraction);
    if !(depth_ok && rest_ok) {
        return Measured::Invalid;
    }
    let depth_stress = 1.0 - reading.depth_base / reading.max_depth_base;
    let spread_stress = (reading.spread_bps / keys.spread_scale_bps).clamp(0.0, 1.0);
    let ephemeral = 1.0 - (reading.bid_persistence + reading.ask_persistence) / 2.0;
    let (sum, terms) = match reading.recovery {
        Some(recovery) => (
            depth_stress + spread_stress + ephemeral + 1.0 - recovery,
            4.0,
        ),
        None => (depth_stress + spread_stress + ephemeral, 3.0),
    };
    Measured::Ready(sum / terms)
}

#[cfg(test)]
mod spec {
    use super::*;

    fn reading(recovery: Option<f64>) -> FragilityReading {
        FragilityReading {
            depth_base: 5.0,
            max_depth_base: 20.0,
            spread_bps: 3.0,
            bid_persistence: 0.9,
            ask_persistence: 0.5,
            recovery,
        }
    }

    fn gauge(reading: FragilityReading) -> Measured<f64> {
        book_fragility(reading, &BookFragilityGaugeSettings::default())
    }

    fn value(reading: FragilityReading) -> f64 {
        match gauge(reading) {
            Measured::Ready(value) => value,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn it_is_the_mean_of_depth_spread_and_ephemeral_stress() {
        // (0.75 + 0.5 + 0.3) / 3
        assert!((value(reading(None)) - 1.55 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn a_resiliency_reading_adds_a_fourth_term() {
        // (0.75 + 0.5 + 0.3 + 0.8) / 4
        assert!((value(reading(Some(0.2))) - 2.35 / 4.0).abs() < 1e-12);
    }

    #[test]
    fn it_stays_between_a_full_calm_book_and_a_broken_one() {
        let calm = FragilityReading {
            depth_base: 20.0,
            spread_bps: 0.0,
            bid_persistence: 1.0,
            ask_persistence: 1.0,
            ..reading(Some(1.0))
        };
        assert_eq!(value(calm), 0.0);
        let broken = FragilityReading {
            depth_base: 0.0,
            spread_bps: 600.0,
            bid_persistence: 0.0,
            ask_persistence: 0.0,
            ..reading(Some(0.0))
        };
        assert_eq!(value(broken), 1.0);
    }

    #[test]
    fn readings_that_cannot_be_a_book_are_invalid() {
        let deeper_than_max = FragilityReading {
            depth_base: 21.0,
            ..reading(None)
        };
        let no_window = FragilityReading {
            max_depth_base: 0.0,
            ..reading(None)
        };
        let bad_fraction = FragilityReading {
            bid_persistence: 1.2,
            ..reading(None)
        };
        for bad in [
            deeper_than_max,
            no_window,
            bad_fraction,
            reading(Some(f64::NAN)),
        ] {
            assert_eq!(gauge(bad), Measured::Invalid);
        }
    }
}
