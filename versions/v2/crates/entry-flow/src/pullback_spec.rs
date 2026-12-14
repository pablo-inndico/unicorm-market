use v2_direction_host::{Picture, PressureRow};
use v2_operation_settings::PullbackSettings;

use crate::record::Instant;
use crate::{Direction, PullbackWatch, WallTrigger};

const T0: u64 = 1_000_000_000;
const SECOND: u64 = 1_000_000;

fn push(from: i64, rate: f64, refill: f64) -> PressureRow {
    PressureRow {
        low_price: 99.0,
        high_price: 101.0,
        from,
        elapsed_us: SECOND,
        pushed_quote: rate,
        push_rate: rate,
        depth_quote: Some(1_000.0),
        refill_ratio: Some(refill),
    }
}

/// A push on the band from `low` to `low + 2`.
fn push_at(low: f64, from: i64, rate: f64, refill: f64) -> PressureRow {
    PressureRow {
        low_price: low,
        high_price: low + 2.0,
        ..push(from, rate, refill)
    }
}

fn instant(seconds: u64, thesis: Option<Direction>, push: Option<PressureRow>) -> Instant {
    Instant {
        at_us: T0 + seconds * SECOND,
        side: None,
        ceiling_bps: None,
        floor_bps: None,
        channel: None,
        strength: 0.0,
        settings_fingerprint: 0,
        push,
        continues: None,
        picture: Picture::default(),
        thesis,
    }
}

/// On, after ten ordinary pushes of 10 to 100 per second: the tenth
/// largest is 90.
fn warmed() -> PullbackWatch {
    let mut watch = PullbackWatch::new(PullbackSettings {
        enabled: true,
        ..PullbackSettings::default()
    });
    for s in 0..10 {
        assert!(
            watch
                .observe(&instant(s, None, Some(push(1, 100.0, 0.5))))
                .is_none()
        );
    }
    watch
}

#[test]
fn a_short_thesis_against_a_rising_context_enters_long_when_the_support_absorbs() {
    let mut watch = warmed();
    assert!(
        watch
            .observe(&instant(10, Some(Direction::Down), None))
            .is_none()
    );
    assert_eq!(watch.open().map(|(side, _)| side), Some(Direction::Up));
    // A buyers' push is not the pullback; a weak sellers' push is ignored.
    assert!(
        watch
            .observe(&instant(11, None, Some(push(1, 900.0, 2.0))))
            .is_none()
    );
    assert!(
        watch
            .observe(&instant(12, None, Some(push(-1, 60.0, 2.0))))
            .is_none()
    );
    let entry = watch
        .observe(&instant(40, None, Some(push(-1, 900.0, 1.5))))
        .expect("the support absorbed a strong pullback");
    assert_eq!(
        (entry.trigger, entry.entry),
        (WallTrigger::Pullback, Direction::Up)
    );
    assert_eq!(entry.waited_us, 30 * SECOND);
    assert!(watch.open().is_none());
}

#[test]
fn a_support_that_gives_cancels_and_a_late_pullback_lapses() {
    let mut watch = warmed();
    watch.observe(&instant(10, Some(Direction::Down), None));
    assert!(
        watch
            .observe(&instant(11, None, Some(push(-1, 900.0, -0.5))))
            .is_none()
    );
    assert!(watch.open().is_none(), "breaking, not pulling back");
    watch.observe(&instant(20, Some(Direction::Up), None));
    assert_eq!(watch.open().map(|(side, _)| side), Some(Direction::Down));
    let late = instant(20 + 301, None, Some(push(1, 900.0, 2.0)));
    assert!(watch.observe(&late).is_none(), "past the wait");
}

#[test]
fn off_it_opens_nothing() {
    let mut watch = PullbackWatch::new(PullbackSettings::default());
    watch.observe(&instant(10, Some(Direction::Down), None));
    assert!(watch.open().is_none());
}

#[test]
fn a_stronger_wall_ahead_holds_the_entry_back() {
    let mut watch = warmed();
    watch.observe(&instant(10, Some(Direction::Down), None));
    // Buyers hit the ceiling above (101-103) at 2 000 per second and it
    // absorbed them.
    let ceiling = push_at(101.0, 1, 2_000.0, 5.0);
    assert!(watch.observe(&instant(11, None, Some(ceiling))).is_none());
    // The support (99-101) absorbs a smaller pullback: the ceiling is
    // stronger.
    assert!(
        watch
            .observe(&instant(12, None, Some(push(-1, 900.0, 3.0))))
            .is_none()
    );
    assert!(watch.open().is_some(), "still waiting");
    // Once the ceiling's push is older than the window, the support wins
    // (on a new intention: the first lapsed after five minutes).
    watch.observe(&instant(605, Some(Direction::Down), None));
    let entry = watch.observe(&instant(613, None, Some(push(-1, 900.0, 3.0))));
    assert_eq!(entry.map(|entry| entry.entry), Some(Direction::Up));
}

#[test]
fn a_push_absorbed_on_the_entry_band_itself_is_not_the_wall_ahead() {
    let mut watch = warmed();
    watch.observe(&instant(10, Some(Direction::Down), None));
    assert!(
        watch
            .observe(&instant(11, None, Some(push(1, 2_000.0, 5.0))))
            .is_none()
    );
    let entry = watch.observe(&instant(12, None, Some(push(-1, 900.0, 3.0))));
    assert_eq!(entry.map(|entry| entry.entry), Some(Direction::Up));
}

#[test]
fn a_zone_ahead_closer_than_the_target_leaves_no_room() {
    let mut watch = warmed().with_round_trip(10.0);
    watch.observe(&instant(10, Some(Direction::Up), None));
    // A short with the floor 1.7 bps below: under 1.6 round trips.
    let mut close = instant(11, None, Some(push(1, 900.0, 2.0)));
    close.floor_bps = Some(1.7);
    assert!(watch.observe(&close).is_none());
    let mut roomy = instant(12, None, Some(push(1, 900.0, 2.0)));
    roomy.floor_bps = Some(20.0);
    let entry = watch.observe(&roomy);
    assert_eq!(entry.map(|entry| entry.entry), Some(Direction::Down));
}
