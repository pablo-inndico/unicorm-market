//! The named conversions between raw venue numbers and the canonical units
//! of the pieces. A piece never converts inline.

/// Basis points in one whole.
const BPS_PER_UNIT: u32 = 10_000;
/// Microseconds in one millisecond.
const MICROS_PER_MILLI: u64 = 1_000;
/// Microseconds in one second.
const MICROS_PER_SECOND: u32 = 1_000_000;

/// A fraction as basis points: `0.01` is `100` bps.
pub(crate) fn bps_from_fraction(fraction: f64) -> f64 {
    fraction * f64::from(BPS_PER_UNIT)
}

/// `after / before - 1`, a fraction; `None` unless `before` is positive and
/// both are finite.
pub(crate) fn relative_change(before: f64, after: f64) -> Option<f64> {
    let change = after / before - 1.0;
    (before > 0.0 && after.is_finite() && change.is_finite()).then_some(change)
}

/// The relative change from `before` to `after` in basis points.
pub(crate) fn change_bps(before: f64, after: f64) -> Option<f64> {
    relative_change(before, after).map(bps_from_fraction)
}

/// Milliseconds as microseconds; `None` on overflow.
pub fn micros_from_millis(millis: u64) -> Option<u64> {
    millis.checked_mul(MICROS_PER_MILLI)
}

/// Microseconds as seconds, for rates stated per second.
pub fn seconds_from_micros(micros: u64) -> f64 {
    micros as f64 / f64::from(MICROS_PER_SECOND)
}

#[cfg(test)]
mod spec {
    use super::*;

    #[test]
    fn a_fraction_is_ten_thousand_basis_points_per_unit() {
        assert_eq!(bps_from_fraction(0.01), 100.0);
        assert_eq!(bps_from_fraction(-0.000_5), -5.0);
    }

    #[test]
    fn a_relative_change_is_signed_and_needs_a_positive_start() {
        assert_eq!(relative_change(100.0, 125.0), Some(0.25));
        assert_eq!(relative_change(100.0, 50.0), Some(-0.5));
        for (before, after) in [(0.0, 1.0), (-1.0, 1.0), (1.0, f64::NAN), (f64::NAN, 1.0)] {
            assert_eq!(relative_change(before, after), None);
        }
    }

    #[test]
    fn a_price_change_in_basis_points_is_the_relative_change_times_ten_thousand() {
        assert_eq!(change_bps(100.0, 125.0), Some(2_500.0));
        assert_eq!(change_bps(0.0, 125.0), None);
    }

    #[test]
    fn milliseconds_become_microseconds_or_nothing_on_overflow() {
        assert_eq!(micros_from_millis(5_000), Some(5_000_000));
        assert_eq!(micros_from_millis(u64::MAX), None);
    }

    #[test]
    fn microseconds_become_seconds() {
        assert_eq!(seconds_from_micros(1_500_000), 1.5);
        assert_eq!(seconds_from_micros(0), 0.0);
    }
}
