//! What a market becomes over the horizon ladder: no side before the long
//! windows exist, and a side only for a move that lasted them.
use std::sync::OnceLock;

use v2_entry_signals::{Direction, HorizonRole};

use crate::fixtures::{SECOND, T0};
use crate::rolling_spec::replay;
use crate::{Call, Measurement, NoCall};

const MEASURE: &str = "direction.mode = measure";
/// The first second measured of the sustained scenario: just before the
/// second context rung, of forty minutes, is covered.
const FROM: u64 = 2_390;

/// Forty-five minutes of the steady stream towards `sign`, measured once
/// per second from `FROM` on. Replayed once per side for every test.
pub(crate) fn sustained(sign: f64) -> &'static [Measurement] {
    static UP: OnceLock<Vec<Measurement>> = OnceLock::new();
    static DOWN: OnceLock<Vec<Measurement>> = OnceLock::new();
    let side = if sign > 0.0 { &UP } else { &DOWN };
    side.get_or_init(|| replay(MEASURE, sign, 45 * 60, FROM))
}

fn second_of(record: &Measurement) -> u64 {
    (record.instant_us() - T0) / SECOND
}

fn warming(role: HorizonRole) -> Call {
    Call::NoTrade(NoCall::WarmingUp(role))
}

/// The families of `role` that vote for `side` on the pieces named `name`.
fn families(record: &Measurement, role: HorizonRole, side: Direction, name: &str) -> usize {
    let now = record.instant_us();
    let mut seen = Vec::new();
    for read in record.evidence() {
        let counts = read.role() == role && read.piece().contains(name);
        if counts && read.vote_at(now) == Some(side) && !seen.contains(&read.family()) {
            seen.push(read.family());
        }
    }
    seen.len()
}

#[test]
fn with_less_history_than_the_thesis_window_the_answer_is_the_thesis_warm_up() {
    let records = replay(MEASURE, 1.0, 600, 0);
    assert_eq!(records.len(), 600);
    for record in &records {
        assert_eq!(
            record.call(),
            warming(HorizonRole::Thesis),
            "{}",
            second_of(record)
        );
    }
}

#[test]
fn with_the_thesis_ready_and_too_few_context_rungs_the_answer_is_the_context_warm_up() {
    // From the first second the thesis window is covered to just before
    // the first context rung, and then with one rung of the two asked for.
    let records = replay(MEASURE, 1.0, 1_300, 601);
    for record in &records {
        assert_eq!(
            record.call(),
            warming(HorizonRole::Context),
            "{}",
            second_of(record)
        );
    }
    let one_rung = records.last().unwrap();
    assert!(families(one_rung, HorizonRole::Thesis, Direction::Up, "@thesis") >= 2);
    assert!(
        families(
            one_rung,
            HorizonRole::Context,
            Direction::Up,
            "@context_short"
        ) >= 2
    );
    assert_eq!(
        families(
            one_rung,
            HorizonRole::Context,
            Direction::Up,
            "@context_mid"
        ),
        0
    );
}

#[test]
fn a_sustained_trend_becomes_a_long_once_two_context_rungs_agree_and_its_mirror_a_short() {
    let (up, down) = (sustained(1.0), sustained(-1.0));
    assert_eq!(up.len(), down.len());
    // The mirrored sequence gives the mirrored record at every instant.
    for (ours, theirs) in up.iter().zip(down) {
        assert_eq!(ours.instant_us(), theirs.instant_us());
        match (ours.call(), theirs.call()) {
            (
                Call::Side {
                    direction,
                    strength,
                },
                Call::Side {
                    direction: other,
                    strength: mirrored,
                },
            ) => {
                assert_eq!((direction, other), (Direction::Up, Direction::Down));
                assert!((strength - mirrored).abs() < 0.02, "{strength} {mirrored}");
            }
            (ours, theirs) => assert_eq!(ours, theirs),
        }
    }
    // The real warm-up: the first side is possible when the forty-minute
    // rung is covered and confirmed on closed grid steps, 2401 s after
    // the first event.
    let first = up
        .iter()
        .find(|record| matches!(record.call(), Call::Side { .. }))
        .unwrap();
    assert_eq!(second_of(first), 2_401);
    for record in up.iter().filter(|record| second_of(record) < 2_400) {
        assert_eq!(record.call(), warming(HorizonRole::Context));
    }
    let (long, short) = (up.last().unwrap(), down.last().unwrap());
    assert!(
        matches!(long.call(), Call::Side { direction: Direction::Up, strength } if strength > 0.3)
    );
    assert!(matches!(
        short.call(),
        Call::Side {
            direction: Direction::Down,
            ..
        }
    ));
    for rung in ["@context_short", "@context_mid"] {
        assert!(
            families(long, HorizonRole::Context, Direction::Up, rung) >= 2,
            "{rung}"
        );
        assert!(
            families(short, HorizonRole::Context, Direction::Down, rung) >= 2,
            "{rung}"
        );
    }
    assert!(families(long, HorizonRole::Thesis, Direction::Up, "@thesis") >= 2);
    assert_eq!(families(long, HorizonRole::Thesis, Direction::Down, ""), 0);
}

#[test]
fn replaying_the_same_events_gives_identical_records() {
    let first = replay(MEASURE, 1.0, 12 * 60, 0);
    let again = replay(MEASURE, 1.0, 12 * 60, 0);
    assert_eq!(first.len(), 12 * 60);
    assert_eq!(first, again);
}

#[test]
fn a_strong_three_minute_move_inside_a_flat_history_names_no_side() {
    use crate::fixtures::{Phase, flat, phased};
    use crate::rolling_spec::replay_events;
    // Eighty-five flat minutes, then ninety basis points in three minutes
    // with the book and the aggressors leaning the same way.
    let burst = Phase {
        seconds: 180,
        drift: 0.000_05,
        queues: (9.0, 1.0),
        trades: (1.0, 0.3),
    };
    for sign in [1.0, -1.0] {
        let events = phased(sign, &[flat(85 * 60), burst]);
        let (records, _) = replay_events(MEASURE, &events, 85 * 60);
        assert_eq!(records.len(), 180);
        for record in &records {
            assert!(
                matches!(record.call(), Call::NoTrade(_)),
                "{} {:?}",
                second_of(record),
                record.call()
            );
        }
        // Every window is covered: this is a refusal, not a warm-up.
        let last = records.last().unwrap();
        assert!(
            matches!(last.call(), Call::NoTrade(NoCall::Fusion(_))),
            "{:?}",
            last.call()
        );
        // The short pieces did see the move.
        let now = last.instant_us();
        let short = |read: &&v2_entry_signals::Evidence| {
            matches!(read.role(), HorizonRole::Risk | HorizonRole::Timing)
        };
        assert!(
            last.evidence()
                .iter()
                .filter(short)
                .any(|read| read.vote_at(now).is_some())
        );
    }
}
