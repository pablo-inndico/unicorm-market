//! A swallowed push blocks its own way for a while, then is forgotten.
use v2_entry_signals::Direction;

use super::{RejectionMemory, rejected};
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

fn push(from: i64, rate: f64, refill: f64) -> Option<PressureRow> {
    Some(PressureRow {
        low_price: 47_985.0,
        high_price: 47_990.0,
        from,
        elapsed_us: 5_000_000,
        pushed_quote: rate * 5.0,
        push_rate: rate,
        depth_quote: Some(500_000.0),
        refill_ratio: Some(refill),
    })
}

#[test]
fn a_ceiling_that_swallowed_buyers_blocks_longs_below_it_until_forgotten() {
    let on = settings("rejection.brake = true");
    let mut memory = RejectionMemory::default();
    memory.add(push(1, 400_000.0, 1.7), 1_000_000_000, &on);
    let below = 47_900.0;
    assert!(memory.blocks(Direction::Up, below, 1_060_000_000, &on));
    assert!(
        !memory.blocks(Direction::Down, below, 1_060_000_000, &on),
        "a ceiling blocks no short"
    );
    // Cleared: the price is above the band.
    assert!(!memory.blocks(Direction::Up, 48_010.0, 1_060_000_000, &on));
    // Forgotten after the memory window (180 s by default).
    assert!(!memory.blocks(Direction::Up, below, 1_181_000_000, &on));
    memory.add(None, 1_181_000_000, &on);
    assert!(!memory.blocks(Direction::Up, below, 1_181_000_000, &on));
}

#[test]
fn weak_or_pulled_pushes_are_not_remembered() {
    let on = settings("rejection.brake = true");
    let mut memory = RejectionMemory::default();
    memory.add(push(1, 20_000.0, 3.0), 1_000_000_000, &on);
    memory.add(push(1, 400_000.0, -2.0), 1_001_000_000, &on);
    assert!(!memory.blocks(Direction::Up, 47_900.0, 1_002_000_000, &on));
    // A floor that swallowed sellers blocks shorts above it.
    memory.add(push(-1, 400_000.0, 2.0), 1_003_000_000, &on);
    assert!(memory.blocks(Direction::Down, 48_050.0, 1_004_000_000, &on));
}

#[test]
fn the_brake_refuses_only_the_blocked_side_and_only_when_on() {
    let on = settings("rejection.brake = true");
    let refused = Call::NoTrade(NoCall::ZoneRejected);
    assert_eq!(rejected(LONG, (true, false), &on), refused);
    assert_eq!(rejected(SHORT, (true, false), &on), SHORT);
    assert_eq!(rejected(SHORT, (false, true), &on), refused);
    assert_eq!(rejected(LONG, (true, false), &settings("")), LONG);
}
