//! A side into an absorbing band is refused only with the brake on.
use v2_entry_signals::Direction;

use super::absorbed;
use crate::fixtures::settings;
use crate::plain::PressureRow;
use crate::{Call, NoCall};

fn push(from: i64, refill_ratio: Option<f64>) -> Option<PressureRow> {
    Some(PressureRow {
        low_price: 100.0,
        high_price: 100.05,
        from,
        elapsed_us: 10_000_000,
        pushed_quote: 80_000.0,
        push_rate: 8_000.0,
        depth_quote: Some(100_000.0),
        refill_ratio,
    })
}

const SHORT: Call = Call::Side {
    direction: Direction::Down,
    strength: 0.7,
};

#[test]
fn a_short_into_a_floor_that_refills_is_refused_with_the_brake_on() {
    let on = settings("zones.absorb_brake = true");
    assert_eq!(
        absorbed(SHORT, push(-1, Some(1.2)), &on),
        Call::NoTrade(NoCall::ZoneAbsorbs)
    );
    // Not refilled, not yet read, pushed the other way, or no push: kept.
    assert_eq!(absorbed(SHORT, push(-1, Some(0.4)), &on), SHORT);
    assert_eq!(absorbed(SHORT, push(-1, None), &on), SHORT);
    assert_eq!(absorbed(SHORT, push(1, Some(3.0)), &on), SHORT);
    assert_eq!(absorbed(SHORT, None, &on), SHORT);
    let long = Call::Side {
        direction: Direction::Up,
        strength: 0.7,
    };
    assert_eq!(
        absorbed(long, push(1, Some(1.0)), &on),
        Call::NoTrade(NoCall::ZoneAbsorbs)
    );
    // Off by default.
    assert_eq!(absorbed(SHORT, push(-1, Some(1.2)), &settings("")), SHORT);
}
