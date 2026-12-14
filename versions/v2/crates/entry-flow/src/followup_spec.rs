//! A fusion proposal is followed for an hour, and cut when the market is
//! not seen.
use v2_direction_host::Picture;

use crate::Direction;
use crate::followup::Followups;
use crate::record::Instant;

const MINUTE: u64 = 60_000_000;
const T0: u64 = 1_796_774_400_000_000;

fn proposed(side: Direction) -> Instant {
    Instant {
        at_us: T0,
        side: Some(side),
        ceiling_bps: Some(4.0),
        floor_bps: None,
        channel: None,
        strength: 0.8,
        settings_fingerprint: 0,
        push: None,
        continues: Some(side),
        picture: Picture {
            range_position: Some(0.95),
            run_sigmas: Some(1.7),
            usual_move_bps: Some(30.0),
            ..Picture::default()
        },
        thesis: None,
    }
}

/// `bps` away from 100 at `minutes` after the proposal.
fn at(followups: &mut Followups, minutes: u64, bps: f64) -> Vec<crate::followup::Followup> {
    followups.advance(T0 + minutes * MINUTE, Some(100.0 * (bps / 10_000.0).exp()))
}

#[test]
fn a_long_keeps_its_marks_its_extremes_and_what_it_was_proposed_in() {
    let mut followups = Followups::new(20 * MINUTE);
    followups.open(&proposed(Direction::Up), Direction::Up, 100.0);
    for (minute, bps) in [(1, 10.0), (5, 20.0), (10, -15.0), (15, 5.0), (30, 40.0)] {
        assert!(at(&mut followups, minute, bps).is_empty());
    }
    for minute in (34..60).step_by(4) {
        assert!(at(&mut followups, minute, 30.0).is_empty());
    }
    let ended = at(&mut followups, 60, 25.0);
    let [done] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    let rounded = done.returns_bps.map(|r| r.map(|r| r.round()));
    assert_eq!(rounded, [Some(20.0), Some(5.0), Some(40.0), Some(25.0)]);
    assert_eq!(
        (done.best_bps.round(), done.best_after_us),
        (40.0, 30 * MINUTE)
    );
    assert_eq!(
        (done.worst_bps.round(), done.worst_after_us),
        (-15.0, 10 * MINUTE)
    );
    assert!(!done.cut);
    assert_eq!(done.picture.run_sigmas, Some(1.7));
    assert_eq!(done.ceiling_bps, Some(4.0));
}

#[test]
fn a_short_reads_a_fall_as_a_gain() {
    let mut followups = Followups::new(5 * MINUTE);
    followups.open(&proposed(Direction::Down), Direction::Down, 100.0);
    for minute in (4..60).step_by(4) {
        assert!(at(&mut followups, minute, -12.0).is_empty());
    }
    let ended = at(&mut followups, 60, -12.0);
    assert_eq!(ended[0].returns_bps[0].map(f64::round), Some(12.0));
    assert_eq!(ended[0].worst_bps, 0.0);
}

#[test]
fn a_market_not_seen_for_the_gap_cuts_the_follow_up() {
    let mut followups = Followups::new(5 * MINUTE);
    followups.open(&proposed(Direction::Up), Direction::Up, 100.0);
    assert!(at(&mut followups, 2, 3.0).is_empty());
    let ended = at(&mut followups, 20, 50.0);
    let [cut] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert!(cut.cut);
    assert_eq!(cut.returns_bps, [None; 4], "the late print is not taken");
    assert_eq!(cut.ended_at_us, T0 + 20 * MINUTE);
}

#[test]
fn a_long_exits_at_the_ceiling_ahead_and_keeps_the_worst_before_it() {
    let mut followups = Followups::new(20 * MINUTE).with_exit_floor(15.0);
    let mut entry = proposed(Direction::Up);
    entry.ceiling_bps = Some(22.0);
    followups.open(&entry, Direction::Up, 100.0);
    for (minute, bps) in [(1, -9.0), (2, 10.0), (3, 23.0), (4, -30.0)] {
        assert!(at(&mut followups, minute, bps).is_empty());
    }
    let ended = at(&mut followups, 60, 0.0);
    let done = &ended[0];
    assert_eq!(done.exit_target_bps, 22.0);
    assert_eq!(done.exit_after_us, Some(3 * MINUTE));
    assert_eq!(done.worst_before_exit_bps.round(), -9.0);
    assert_eq!(
        done.worst_bps.round(),
        -30.0,
        "the hour still sees the rest"
    );
}

#[test]
fn a_zone_closer_than_the_floor_and_no_zone_both_take_the_floor() {
    let mut followups = Followups::new(20 * MINUTE).with_exit_floor(15.0);
    followups.open(&proposed(Direction::Up), Direction::Up, 100.0);
    followups.open(&proposed(Direction::Down), Direction::Down, 100.0);
    for minute in (1..60).step_by(4) {
        assert!(at(&mut followups, minute, 14.0).is_empty());
    }
    let ended = at(&mut followups, 60, 16.0);
    let [long, short] = ended.as_slice() else {
        panic!("{ended:?}")
    };
    assert_eq!(
        (long.exit_target_bps, long.exit_after_us),
        (15.0, Some(60 * MINUTE))
    );
    assert_eq!((short.exit_target_bps, short.exit_after_us), (15.0, None));
    assert_eq!(short.worst_before_exit_bps.round(), -16.0);
}
