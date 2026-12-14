//! An intention waits for a strong push into the band ahead: a band that
//! gives way is entered with, one that absorbs is entered against.
use v2_direction_host::{Picture, PressureRow};
use v2_operation_settings::{OperationCandidate, WallSettings};

use crate::Direction;
use crate::record::Instant;
use crate::wall::{WallOutcome, WallWatch};

const SECOND: u64 = 1_000_000;
const T0: u64 = 1_796_774_400_000_000;

fn keys(text: &str) -> WallSettings {
    let snapshot = OperationCandidate::parse(text).unwrap().accept(1).unwrap();
    snapshot.direction.wall
}

fn at(second: u64, push: Option<(i64, f64, f64)>) -> Instant {
    Instant {
        at_us: T0 + second * SECOND,
        side: None,
        ceiling_bps: None,
        floor_bps: None,
        channel: None,
        strength: 0.0,
        settings_fingerprint: 0,
        push: push.map(|(from, rate, refill)| PressureRow {
            low_price: 100.0,
            high_price: 100.05,
            from,
            elapsed_us: 5 * SECOND,
            pushed_quote: rate * 5.0,
            push_rate: rate,
            depth_quote: Some(50_000.0),
            refill_ratio: Some(refill),
        }),
        continues: None,
        picture: Picture::default(),
        thesis: None,
    }
}

/// A watch that has seen ten ordinary pushes of 10 000 a second.
fn warmed(text: &str) -> WallWatch {
    let mut watch = WallWatch::new(keys(text));
    for second in 0..10 {
        assert!(
            watch
                .observe(&at(second, Some((1, 10_000.0, 0.5))))
                .is_empty()
        );
    }
    watch
}

#[test]
fn a_long_into_a_ceiling_that_absorbs_turns_short() {
    let mut watch = warmed("wall.enabled = true");
    watch.intend(Direction::Up, T0 + 10 * SECOND);
    // A weak push and a strong push from the sellers decide nothing.
    assert!(watch.observe(&at(11, Some((1, 20_000.0, 2.0)))).is_empty());
    assert!(watch.observe(&at(12, Some((-1, 90_000.0, 2.0)))).is_empty());
    let ended = watch.observe(&at(40, Some((1, 80_000.0, 1.3))));
    let [entry] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert_eq!(entry.outcome, WallOutcome::Absorbs);
    assert_eq!(
        (entry.intended, entry.entry),
        (Direction::Up, Direction::Down)
    );
    assert_eq!(entry.waited_us, 30 * SECOND);
}

#[test]
fn a_short_into_a_floor_that_gives_way_stays_short() {
    let mut watch = warmed("wall.enabled = true");
    watch.intend(Direction::Down, T0 + 10 * SECOND);
    let ended = watch.observe(&at(15, Some((-1, 70_000.0, -2.0))));
    let [entry] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert_eq!(entry.outcome, WallOutcome::Gives);
    assert_eq!(entry.entry, Direction::Down);
}

#[test]
fn an_intention_lapses_at_its_deadline_and_off_opens_none() {
    let mut watch = warmed("wall.enabled = true\nwall.wait_us = 60000000");
    watch.intend(Direction::Up, T0 + 10 * SECOND);
    assert!(watch.observe(&at(71, None)).is_empty());
    assert!(
        watch.observe(&at(72, Some((1, 90_000.0, 2.0)))).is_empty(),
        "lapsed"
    );
    let mut off = warmed("");
    off.intend(Direction::Up, T0 + 10 * SECOND);
    assert!(off.observe(&at(11, Some((1, 90_000.0, 2.0)))).is_empty());
}

#[test]
fn a_band_neither_pulled_nor_refilled_decides_nothing() {
    let mut watch = warmed("wall.enabled = true");
    watch.intend(Direction::Up, T0 + 10 * SECOND);
    assert!(watch.observe(&at(11, Some((1, 90_000.0, 0.4)))).is_empty());
    let ended = watch.observe(&at(12, Some((1, 90_000.0, -0.1))));
    assert_eq!(ended[0].outcome, WallOutcome::Gives);
}

#[test]
fn a_contradicted_thesis_waits_only_when_its_key_is_on() {
    use crate::WallTrigger;
    let mut off = warmed("wall.enabled = true");
    off.intend_thesis(Direction::Down, T0 + 10 * SECOND);
    assert!(off.observe(&at(11, Some((-1, 90_000.0, 2.0)))).is_empty());
    let mut on = warmed("wall.enabled = true\nwall.from_thesis = true");
    on.intend_thesis(Direction::Down, T0 + 10 * SECOND);
    let ended = on.observe(&at(11, Some((-1, 90_000.0, 2.0))));
    let [entry] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert_eq!(entry.trigger, WallTrigger::Thesis);
    assert_eq!(
        (entry.outcome, entry.entry),
        (WallOutcome::Absorbs, Direction::Up)
    );
}

#[test]
fn a_strong_push_decides_by_itself_once_per_side_per_wait() {
    use crate::WallTrigger;
    let mut watch = warmed("wall.enabled = true\nwall.from_push = true");
    // Buyers push hard into a ceiling that refills: short at once.
    let ended = watch.observe(&at(11, Some((1, 90_000.0, 1.5))));
    let [entry] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert_eq!(entry.trigger, WallTrigger::Push);
    assert_eq!(
        (entry.intended, entry.entry),
        (Direction::Up, Direction::Down)
    );
    assert_eq!(entry.waited_us, 0);
    // The same side cools down for the wait; the other side does not.
    assert!(watch.observe(&at(20, Some((1, 90_000.0, 1.5)))).is_empty());
    let other = watch.observe(&at(21, Some((-1, 90_000.0, -1.0))));
    assert_eq!(other[0].entry, Direction::Down, "a floor pulled: short");
    let later = watch.observe(&at(11 + 301, Some((1, 90_000.0, 1.5))));
    assert_eq!(later.len(), 1, "after the wait the side may fire again");
    // Off: a push alone decides nothing.
    let mut off = warmed("wall.enabled = true");
    assert!(off.observe(&at(11, Some((1, 90_000.0, 1.5)))).is_empty());
}
