//! Shared readings of a raw number as a signed measurement. Every piece
//! that needs one of these uses this single definition.
use super::Measured;

/// Any finite number.
pub(crate) fn finite(value: f64) -> Measured<f64> {
    if value.is_finite() {
        Measured::Ready(value)
    } else {
        Measured::Invalid
    }
}

/// A ratio: a finite number in `[-1, 1]`.
pub(crate) fn ratio(value: f64) -> Measured<f64> {
    if value.is_finite() && value.abs() <= 1.0 {
        Measured::Ready(value)
    } else {
        Measured::Invalid
    }
}

/// `(up - down) / (up + down)` of two non-negative amounts in the same
/// unit; a ratio in `[-1, 1]`. Without any amount there is nothing to lean
/// on and the reading is zero.
pub(crate) fn imbalance(up: f64, down: f64) -> Measured<f64> {
    let total = up + down;
    if !(up >= 0.0 && down >= 0.0 && total.is_finite()) {
        return Measured::Invalid;
    }
    if total == 0.0 {
        return Measured::Ready(0.0);
    }
    Measured::Ready((up - down) / total)
}

/// A number clamped to `[0, 1]`.
pub(crate) fn unit(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

#[cfg(test)]
mod spec {
    use super::*;

    #[test]
    fn a_finite_number_is_ready_and_anything_else_is_invalid() {
        assert_eq!(finite(-3.5), Measured::Ready(-3.5));
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(finite(value), Measured::Invalid);
        }
    }

    #[test]
    fn a_ratio_stays_within_one_on_both_sides() {
        assert_eq!(ratio(-1.0), Measured::Ready(-1.0));
        assert_eq!(ratio(1.0), Measured::Ready(1.0));
        for value in [1.000_001, -1.000_001, f64::NAN] {
            assert_eq!(ratio(value), Measured::Invalid);
        }
    }

    #[test]
    fn an_imbalance_is_the_net_over_the_total_and_mirrors_with_its_sides() {
        assert_eq!(imbalance(3.0, 1.0), Measured::Ready(0.5));
        assert_eq!(imbalance(1.0, 3.0), Measured::Ready(-0.5));
        assert_eq!(imbalance(0.0, 0.0), Measured::Ready(0.0));
    }

    #[test]
    fn an_imbalance_of_negative_or_non_finite_amounts_is_invalid() {
        for (up, down) in [
            (-1.0, 2.0),
            (2.0, -1.0),
            (f64::NAN, 1.0),
            (f64::MAX, f64::MAX),
        ] {
            assert_eq!(imbalance(up, down), Measured::Invalid);
        }
    }

    #[test]
    fn unit_clamps_to_zero_and_one() {
        assert_eq!(unit(-0.5), 0.0);
        assert_eq!(unit(0.25), 0.25);
        assert_eq!(unit(7.0), 1.0);
    }
}
