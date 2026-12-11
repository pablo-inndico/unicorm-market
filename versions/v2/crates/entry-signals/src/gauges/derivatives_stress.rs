//! Derivatives stress, ported from V1.
//!
//! Definition: how stretched funding, basis and open interest are, taken
//! together.
//! Formula, as in V1: each available term is `weight x clamp(|x| / scale,
//! 0, 1)` for the funding rate, the basis in basis points and the
//! relative open-interest change; the gauge is the sum of the terms over
//! the sum of the weights of the terms that are available.
//! Units: fraction per funding interval, basis points and a fraction in;
//! fraction in `[0, 1]` out.
//! Source: V1 formula, which reported `available terms / 3` as
//! reliability; no published estimator.
//! Honest status: the scales 0.0005, 25 bps and 0.05 and the weights
//! 0.5/0.25/0.25 are V1 constants without a derivation, kept as keys of
//! `gauge_derivatives_stress`. The absolute values discard the side, so
//! it is a gauge and not a piece. Nothing is validated.
use crate::units::{BasisPoints, Ratio};
use v2_operation_settings::DerivativesStressGaugeSettings;

use crate::pieces::Measured;

/// The derivatives readings that are available at one observation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DerivativesReading {
    /// Funding rate as a fraction per funding interval.
    pub funding_rate: Option<Ratio>,
    pub basis_bps: Option<BasisPoints>,
    /// Relative change of open interest, a fraction.
    pub oi_change: Option<Ratio>,
}

/// The stress of the available terms, in `[0, 1]`; warming up without any.
pub fn derivatives_stress(
    reading: DerivativesReading,
    keys: &DerivativesStressGaugeSettings,
) -> Measured<f64> {
    let terms = [
        (
            reading.funding_rate,
            keys.funding_scale,
            keys.funding_weight,
        ),
        (reading.basis_bps, keys.basis_scale_bps, keys.basis_weight),
        (reading.oi_change, keys.oi_scale, keys.oi_weight),
    ];
    let (mut stress, mut weight) = (0.0, 0.0);
    for (value, scale, term_weight) in terms {
        let Some(value) = value else { continue };
        if !value.is_finite() {
            return Measured::Invalid;
        }
        stress += term_weight * (value.abs() / scale).clamp(0.0, 1.0);
        weight += term_weight;
    }
    if weight == 0.0 {
        return Measured::WarmingUp;
    }
    Measured::Ready(stress / weight)
}

#[cfg(test)]
mod spec {
    use super::*;

    fn gauge(reading: DerivativesReading) -> Measured<f64> {
        derivatives_stress(reading, &DerivativesStressGaugeSettings::default())
    }

    fn value(reading: DerivativesReading) -> f64 {
        match gauge(reading) {
            Measured::Ready(value) => value,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_v1_reference_case_is_ninety_percent() {
        // 0.5 x 0.8 + 0.25 x 1 + 0.25 x 1
        let reading = DerivativesReading {
            funding_rate: Some(-0.0004),
            basis_bps: Some(100.0),
            oi_change: Some(0.10),
        };
        assert!((value(reading) - 0.9).abs() < 1e-12);
    }

    #[test]
    fn the_side_of_each_term_is_discarded() {
        let long = DerivativesReading {
            funding_rate: Some(0.0002),
            ..Default::default()
        };
        let short = DerivativesReading {
            funding_rate: Some(-0.0002),
            ..Default::default()
        };
        assert_eq!(value(long), value(short));
        assert!((value(long) - 0.4).abs() < 1e-12);
    }

    #[test]
    fn a_missing_term_leaves_the_weight_to_the_others() {
        // (0.25 x 0.5 + 0.25 x 1) / 0.5
        let reading = DerivativesReading {
            funding_rate: None,
            basis_bps: Some(12.5),
            oi_change: Some(-0.2),
        };
        assert!((value(reading) - 0.75).abs() < 1e-12);
    }

    #[test]
    fn no_term_is_warming_up_and_a_non_finite_one_is_invalid() {
        assert_eq!(gauge(DerivativesReading::default()), Measured::WarmingUp);
        let broken = DerivativesReading {
            basis_bps: Some(f64::NAN),
            ..Default::default()
        };
        assert_eq!(gauge(broken), Measured::Invalid);
    }
}
