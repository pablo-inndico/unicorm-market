//! The level follows the basis; the shift is what departs from it.
use v2_entry_signals::pieces::{Frozen, Measured};

use super::BasisLevel;

const S: u64 = 1_000_000;

fn ready(value: f64) -> Frozen<f64> {
    Frozen::new(Measured::Ready(value), 0)
}

#[test]
fn a_standing_basis_shifts_by_nothing_once_warm() {
    let mut level = BasisLevel::default();
    for second in 0..=600 {
        level.add(second * S, -5.0, 600 * S);
    }
    assert_eq!(
        level.shift(ready(-5.0), 300 * S, 600 * S).ready(),
        None,
        "still warming"
    );
    let shift = *level.shift(ready(-5.0), 600 * S, 600 * S).ready().unwrap();
    assert!(shift.abs() < 1e-9, "{shift}");
    let jump = *level.shift(ready(-2.0), 600 * S, 600 * S).ready().unwrap();
    assert!((jump - 3.0).abs() < 1e-9, "{jump}");
}

#[test]
fn the_level_moves_toward_a_new_basis_by_the_time_constant() {
    let mut level = BasisLevel::default();
    level.add(0, -5.0, 100 * S);
    level.add(100 * S, 5.0, 100 * S);
    // One constant later the level covered 1 - 1/e of the step of 10.
    let shift = *level.shift(ready(5.0), 100 * S, 100 * S).ready().unwrap();
    let expected = 10.0 * (-1.0_f64).exp();
    assert!((shift - expected).abs() < 1e-9, "{shift}");
    // A reading out of time order or not finite leaves it alone; off adds nothing.
    level.add(50 * S, 100.0, 100 * S);
    level.add(200 * S, f64::NAN, 100 * S);
    let mut off = BasisLevel::default();
    off.add(0, 3.0, 0);
    assert_eq!(off.shift(ready(3.0), S, 0).ready(), None);
    assert_eq!(
        *level.shift(ready(5.0), 100 * S, 100 * S).ready().unwrap(),
        shift
    );
}
