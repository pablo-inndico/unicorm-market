//! A resting entry fills only when the market trades through it in
//! time; filled, it is followed from its own price; alike for both sides.
use v2_entry_signals::{Direction, PathOutcome};

use super::{PassiveBook, PassiveKeys, PassiveOrder, PassiveResolved};
use crate::Source;

const SECOND: u64 = 1_000_000;
const T0: u64 = 1_796_774_400_000_000;

fn book() -> PassiveBook {
    PassiveBook::new(PassiveKeys {
        timeout_us: 30 * SECOND,
        tick_quote: 0.1,
        horizon_us: 600 * SECOND,
        max_gap_us: 30 * SECOND,
        capacity: 4,
    })
}

fn order(side: Direction, limit_price: f64) -> PassiveOrder {
    PassiveOrder {
        source: Source::Fusion,
        side,
        placed_at_us: T0,
        limit_price,
        target_bps: 20.0,
        stop_bps: 10.0,
    }
}

#[test]
fn a_print_at_the_price_does_not_fill_and_one_a_tick_through_does() {
    let mut resting = book();
    resting.place(order(Direction::Up, 100.0));
    resting.traded(T0 + SECOND, 100.0);
    resting.traded(T0 + SECOND, 99.95);
    assert_eq!(resting.open(), (1, 0));
    resting.traded(T0 + 2 * SECOND, 99.9);
    assert_eq!(resting.open(), (0, 1));
    // Followed from its own price: 20 bps above 100 is the target.
    assert_eq!(resting.observe(T0 + 3 * SECOND, 100.19), []);
    let ended = resting.observe(T0 + 4 * SECOND, 100.2);
    assert_eq!(
        ended,
        [PassiveResolved {
            order: order(Direction::Up, 100.0),
            resolved_at_us: T0 + 4 * SECOND,
            filled_at_us: Some(T0 + 2 * SECOND),
            outcome: Some(PathOutcome::Target),
        }]
    );
    assert_eq!(resting.open(), (0, 0));
}

#[test]
fn an_order_nobody_traded_through_in_time_is_recorded_as_not_filled() {
    let mut resting = book();
    resting.place(order(Direction::Up, 100.0));
    assert_eq!(resting.observe(T0 + 30 * SECOND, 100.3), []);
    // A print through it after the timeout fills nothing.
    resting.traded(T0 + 31 * SECOND, 99.0);
    assert_eq!(resting.open(), (1, 0));
    let ended = resting.observe(T0 + 31 * SECOND, 100.3);
    assert_eq!(
        ended,
        [PassiveResolved {
            order: order(Direction::Up, 100.0),
            resolved_at_us: T0 + 31 * SECOND,
            filled_at_us: None,
            outcome: None,
        }]
    );
}

#[test]
fn a_short_is_the_mirror_of_a_long() {
    let mut resting = book();
    resting.place(order(Direction::Down, 100.0));
    resting.traded(T0 + SECOND, 100.05);
    assert_eq!(resting.open(), (1, 0));
    resting.traded(T0 + SECOND, 100.1);
    assert_eq!(resting.open(), (0, 1));
    // More than 10 bps against a short from 100 is its stop.
    let ended = resting.observe(T0 + 2 * SECOND, 100.11);
    assert_eq!(ended[0].outcome, Some(PathOutcome::Stop));
}

#[test]
fn the_memory_is_bounded() {
    let mut resting = book();
    for step in 0..10 {
        resting.place(PassiveOrder {
            placed_at_us: T0 + step,
            ..order(Direction::Up, 100.0)
        });
    }
    assert_eq!(resting.open(), (4, 0));
    resting.traded(T0 + SECOND, 99.0);
    assert_eq!(resting.open(), (0, 4));
}
