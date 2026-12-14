//! Chasing the edge is refused; the other edge and a breakout are kept.
use v2_entry_signals::Direction;

use super::{chased, position};
use crate::fixtures::settings;
use crate::plain::PressureRow;
use crate::{Call, NoCall};

const LONG: Call = Call::Side {
    direction: Direction::Up,
    strength: 0.8,
};
const SHORT: Call = Call::Side {
    direction: Direction::Down,
    strength: 0.8,
};

fn pushed(from: i64, refill: f64) -> Option<PressureRow> {
    Some(PressureRow {
        low_price: 100.0,
        high_price: 100.05,
        from,
        elapsed_us: 5_000_000,
        pushed_quote: 400_000.0,
        push_rate: 80_000.0,
        depth_quote: Some(50_000.0),
        refill_ratio: Some(refill),
    })
}

#[test]
fn position_reads_the_place_in_a_wide_enough_range() {
    assert_eq!(position(100.0, 99.0, 101.0, 15.0), Some(0.5));
    assert_eq!(position(101.0, 99.0, 101.0, 15.0), Some(1.0));
    assert_eq!(position(100.0, 99.99, 100.01, 15.0), None, "2 bps wide");
    assert_eq!(position(100.0, 100.0, 100.0, 0.0), None, "flat");
}

#[test]
fn a_long_at_the_top_and_a_short_at_the_bottom_are_refused() {
    let on = settings("location.brake = true");
    let refused = Call::NoTrade(NoCall::ChasesEdge);
    assert_eq!(chased(LONG, Some(0.9), Some(1.0), None, &on), refused);
    assert_eq!(chased(SHORT, Some(0.1), Some(1.0), None, &on), refused);
    // The other edge, the middle and an unread range keep the side.
    assert_eq!(chased(LONG, Some(0.1), Some(1.0), None, &on), LONG);
    assert_eq!(chased(SHORT, Some(0.9), Some(1.0), None, &on), SHORT);
    assert_eq!(chased(LONG, Some(0.5), Some(1.0), None, &on), LONG);
    assert_eq!(chased(LONG, None, Some(1.0), None, &on), LONG);
    // Off keeps everything.
    assert_eq!(
        chased(LONG, Some(0.9), Some(1.0), None, &settings("")),
        LONG
    );
}

#[test]
fn a_breakout_with_volume_through_a_pulled_band_is_kept() {
    let on = settings("location.brake = true");
    assert_eq!(
        chased(LONG, Some(0.95), Some(2.0), pushed(1, -3.0), &on),
        LONG
    );
    // Without volume, or with the band refilling, it is still a chase.
    let refused = Call::NoTrade(NoCall::ChasesEdge);
    assert_eq!(
        chased(LONG, Some(0.95), Some(1.0), pushed(1, -3.0), &on),
        refused
    );
    assert_eq!(
        chased(LONG, Some(0.95), Some(2.0), pushed(1, 1.2), &on),
        refused
    );
    // A push from the other side is no breakout of this one.
    assert_eq!(
        chased(LONG, Some(0.95), Some(2.0), pushed(-1, -3.0), &on),
        refused
    );
}
