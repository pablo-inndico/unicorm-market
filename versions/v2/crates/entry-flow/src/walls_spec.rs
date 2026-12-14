//! A pulled or outweighed zone ahead is no wall; a refilling one is.
use v2_direction_host::PressureRow;
use v2_entry_signals::Direction;
use v2_operation_settings::OperationCandidate;

use super::{around, spent};
use crate::record::Instant;

fn push(from: i64, pushed: f64, depth: f64, refill: f64) -> Option<PressureRow> {
    Some(PressureRow {
        low_price: 47_680.0,
        high_price: 47_685.0,
        from,
        elapsed_us: 5_000_000,
        pushed_quote: pushed,
        push_rate: pushed / 5.0,
        depth_quote: Some(depth),
        refill_ratio: Some(refill),
    })
}

#[test]
fn a_pulled_or_outweighed_band_is_spent_and_a_refilling_one_is_not() {
    let down = Direction::Down;
    assert!(
        spent(down, push(-1, 100_000.0, 500_000.0, -0.9), 1.0),
        "pulled"
    );
    assert!(
        spent(down, push(-1, 600_000.0, 500_000.0, 0.5), 1.0),
        "outweighed"
    );
    assert!(
        !spent(down, push(-1, 100_000.0, 500_000.0, 1.4), 1.0),
        "refilling"
    );
    assert!(
        !spent(down, push(1, 600_000.0, 500_000.0, -3.0), 1.0),
        "other way"
    );
    assert!(!spent(down, None, 1.0));
}

#[test]
fn the_zone_ahead_is_dropped_only_with_the_key_on() {
    let instant = Instant {
        at_us: 1,
        side: Some(Direction::Down),
        ceiling_bps: Some(9.0),
        floor_bps: Some(2.0),
        channel: None,
        strength: 0.5,
        settings_fingerprint: 0,
        push: push(-1, 100_000.0, 500_000.0, -2.0),
    };
    let off = OperationCandidate::default().accept(1).unwrap();
    assert_eq!(
        around(Direction::Down, &instant, &off.direction.structure).ahead_bps,
        Some(2.0)
    );
    let on = OperationCandidate::parse("structure.pass_spent_walls = true")
        .unwrap()
        .accept(1)
        .unwrap();
    let zones = around(Direction::Down, &instant, &on.direction.structure);
    assert_eq!(zones.ahead_bps, None);
    assert_eq!(zones.behind_bps, Some(9.0), "the stop side keeps its zone");
}
