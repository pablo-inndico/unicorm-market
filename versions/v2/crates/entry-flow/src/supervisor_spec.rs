use v2_direction_host::{Picture, PressureRow};
use v2_operation_settings::SupervisorSettings;

use crate::record::Instant;
use crate::{Direction, ExitReason, Supervised, Supervisor};

const T0: u64 = 1_000_000_000;
const SECOND: u64 = 1_000_000;

fn keys() -> SupervisorSettings {
    SupervisorSettings {
        enabled: true,
        ..SupervisorSettings::default()
    }
}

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

fn instant(seconds: u64, push: Option<PressureRow>) -> Instant {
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
        thesis: None,
    }
}

/// `bps` below 100: the mid where a short gains `bps`.
fn below(bps: f64) -> f64 {
    100.0 * (-bps / 10_000.0).exp()
}

/// A supervisor that has seen ordinary pushes of 100 per second.
fn warmed() -> Supervisor {
    let mut supervisor = Supervisor::new(keys(), 10.0);
    for s in 0..10 {
        assert!(
            supervisor
                .observe(&instant(s, Some(push(1, 100.0, 0.5))), 100.0)
                .is_none()
        );
    }
    supervisor
}

#[test]
fn a_short_rides_until_a_strong_sell_push_is_absorbed_ahead() {
    let mut supervisor = warmed();
    let opened = supervisor.propose(Direction::Down, T0 + 10 * SECOND, 100.0, Some(20.0));
    assert!(matches!(opened, Some(Supervised::Opened(p)) if p.stop_bps == 40.0));
    // Absorbed, but not yet past 1.6 round trips: it stays.
    let early = instant(11, Some(push(-1, 900.0, 2.0)));
    assert!(supervisor.observe(&early, below(10.0)).is_none());
    // A buy push into a band that gives, but no loss: it stays.
    let scare = instant(12, Some(push(1, 900.0, -1.0)));
    assert!(supervisor.observe(&scare, below(2.0)).is_none());
    // Later shorts reinforce, a long contradicts, none opens.
    assert!(
        supervisor
            .propose(Direction::Down, T0 + 13 * SECOND, below(5.0), Some(20.0))
            .is_none()
    );
    assert!(
        supervisor
            .propose(Direction::Up, T0 + 14 * SECOND, below(5.0), Some(20.0))
            .is_none()
    );
    let spent = instant(15, Some(push(-1, 900.0, 1.2)));
    let Some(Supervised::Closed(close)) = supervisor.observe(&spent, below(30.0)) else {
        panic!("closes on the absorbed push in favor")
    };
    assert_eq!(close.reason, ExitReason::Absorbed);
    assert_eq!(close.result_bps.round(), 30.0);
    assert_eq!(
        (close.position.reinforced, close.position.contradicted),
        (1, 1)
    );
    assert_eq!(close.position.worst_bps.round(), 0.0);
    assert!(supervisor.open().is_none(), "flat again");
}

#[test]
fn a_long_in_loss_closes_when_the_band_behind_gives_under_sellers() {
    let mut supervisor = warmed();
    supervisor.propose(Direction::Up, T0 + 10 * SECOND, 100.0, Some(20.0));
    let gives = instant(11, Some(push(-1, 900.0, -0.5)));
    let Some(Supervised::Closed(close)) = supervisor.observe(&gives, below(9.0)) else {
        panic!("protects at a loss of 0.8 round trips or more")
    };
    assert_eq!(close.reason, ExitReason::BehindGave);
    assert_eq!(close.result_bps.round(), -9.0);
}

#[test]
fn the_emergency_stop_and_the_deadline_close_it() {
    let mut supervisor = warmed();
    supervisor.propose(Direction::Up, T0 + 10 * SECOND, 100.0, Some(20.0));
    let Some(Supervised::Closed(close)) = supervisor.observe(&instant(11, None), below(41.0))
    else {
        panic!("two sigmas against")
    };
    assert_eq!(close.reason, ExitReason::Stop);
    // After the two-minute pause.
    supervisor.propose(Direction::Up, T0 + 200 * SECOND, 100.0, Some(20.0));
    assert!(supervisor.observe(&instant(210, None), 100.0).is_none());
    let late = instant(200 + 3_600, None);
    let Some(Supervised::Closed(close)) = supervisor.observe(&late, 100.0) else {
        panic!("an hour later")
    };
    assert_eq!(close.reason, ExitReason::Deadline);
}

#[test]
fn off_or_without_volatility_it_opens_nothing() {
    let mut off = Supervisor::new(SupervisorSettings::default(), 10.0);
    assert!(off.propose(Direction::Up, T0, 100.0, Some(20.0)).is_none());
    let mut blind = warmed();
    assert!(blind.propose(Direction::Up, T0, 100.0, None).is_none());
    assert!(blind.open().is_none());
}

#[test]
fn a_push_against_with_no_refill_read_cuts_the_loss_and_a_pause_follows() {
    let mut supervisor = warmed();
    supervisor.propose(Direction::Down, T0 + 10 * SECOND, 100.0, Some(20.0));
    let mut blind = push(1, 900.0, 0.0);
    blind.refill_ratio = None;
    let cut = supervisor.observe(&instant(11, Some(blind)), below(-9.0));
    assert!(matches!(cut, Some(Supervised::Closed(c)) if c.reason == ExitReason::BehindGave));
    // Nothing opens inside the pause; after it, a side opens again.
    let at = |s: u64| T0 + s * SECOND;
    assert!(
        supervisor
            .propose(Direction::Up, at(11), 100.0, Some(20.0))
            .is_none()
    );
    assert!(
        supervisor
            .propose(Direction::Up, at(11 + 119), 100.0, Some(20.0))
            .is_none()
    );
    assert!(
        supervisor
            .propose(Direction::Up, at(11 + 120), 100.0, Some(20.0))
            .is_some()
    );
}
