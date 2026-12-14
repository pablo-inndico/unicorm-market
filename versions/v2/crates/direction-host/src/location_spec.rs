//! Chasing the edge is refused; the other edge and a breakout are kept.
use v2_entry_signals::Direction;

use super::{Place, chased, position, usual_move};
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

fn at(position: Option<f64>) -> Place {
    Place {
        position,
        run: None,
        usual_bps: None,
    }
}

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
    assert_eq!(chased(LONG, at(Some(0.9)), Some(1.0), None, &on), refused);
    assert_eq!(chased(SHORT, at(Some(0.1)), Some(1.0), None, &on), refused);
    // The other edge, the middle and an unread range keep the side.
    assert_eq!(chased(LONG, at(Some(0.1)), Some(1.0), None, &on), LONG);
    assert_eq!(chased(SHORT, at(Some(0.9)), Some(1.0), None, &on), SHORT);
    assert_eq!(chased(LONG, at(Some(0.5)), Some(1.0), None, &on), LONG);
    assert_eq!(chased(LONG, at(None), Some(1.0), None, &on), LONG);
    // Off keeps everything.
    assert_eq!(
        chased(LONG, at(Some(0.9)), Some(1.0), None, &settings("")),
        LONG
    );
}

#[test]
fn a_breakout_with_volume_through_a_pulled_band_is_kept() {
    let on = settings("location.brake = true");
    assert_eq!(
        chased(LONG, at(Some(0.95)), Some(2.0), pushed(1, -3.0), &on),
        LONG
    );
    // Without volume, or with the band refilling, it is still a chase.
    let refused = Call::NoTrade(NoCall::ChasesEdge);
    assert_eq!(
        chased(LONG, at(Some(0.95)), Some(1.0), pushed(1, -3.0), &on),
        refused
    );
    assert_eq!(
        chased(LONG, at(Some(0.95)), Some(2.0), pushed(1, 1.2), &on),
        refused
    );
    // A push from the other side is no breakout of this one.
    assert_eq!(
        chased(LONG, at(Some(0.95)), Some(2.0), pushed(-1, -3.0), &on),
        refused
    );
}

#[test]
fn a_side_after_a_run_of_many_usual_moves_its_way_is_refused() {
    let on = settings("location.brake = true");
    let refused = Call::NoTrade(NoCall::ChasesEdge);
    let ran = |run| Place {
        position: Some(0.5),
        run: Some(run),
        usual_bps: Some(30.0),
    };
    // 1.5 usual moves up: a long follows too late; a short is kept.
    assert_eq!(chased(LONG, ran(1.6), Some(1.0), None, &on), refused);
    assert_eq!(chased(SHORT, ran(1.6), Some(1.0), None, &on), SHORT);
    assert_eq!(chased(SHORT, ran(-1.6), Some(1.0), None, &on), refused);
    assert_eq!(chased(LONG, ran(1.2), Some(1.0), None, &on), LONG);
    // Even a breakout does not lift it.
    assert_eq!(
        chased(LONG, ran(2.0), Some(3.0), pushed(1, -3.0), &on),
        refused
    );
    // Off keeps everything.
    assert_eq!(chased(LONG, ran(3.0), Some(1.0), None, &settings("")), LONG);
}

#[test]
fn the_usual_move_scales_with_the_market_and_needs_thirty_returns() {
    // Closes alternating +-10 bps: one-minute sd about 10 bps, 30 minutes
    // about 10 x sqrt(30).
    let calm: Vec<f64> = (0..61)
        .map(|i| 100.0 * if i % 2 == 0 { 1.0 } else { 1.001 })
        .collect();
    let wild: Vec<f64> = (0..61)
        .map(|i| 100.0 * if i % 2 == 0 { 1.0 } else { 1.002 })
        .collect();
    let calm_move = usual_move(&calm, 30.0).unwrap();
    assert!((calm_move - 10.0 * 30f64.sqrt()).abs() < 1.0, "{calm_move}");
    // Twice the volatility, twice the usual move.
    let ratio = usual_move(&wild, 30.0).unwrap() / calm_move;
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
    assert_eq!(usual_move(&calm[..30], 30.0), None, "29 returns");
    assert_eq!(usual_move(&[100.0; 40], 30.0), None, "flat");
}
