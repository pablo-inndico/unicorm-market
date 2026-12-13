//! A slow piece keeps the side it voted for while its reading keeps its
//! sign, only under `fusion.hold_slow_votes`.
use v2_entry_signals::Direction;
use v2_runtime_core::EvidenceSnapshot;

use crate::fixtures::{Phase, phased};
use crate::{DecisionInput, Measurement, RollingState, measure};

const PIECE: &str = "trend@thesis";

/// A rise in steps: a minute up, half a minute of slight give back.
fn stepping() -> Vec<Phase> {
    let leg = |seconds, drift| Phase {
        seconds,
        drift,
        queues: (3.0, 3.0),
        trades: (0.6, 0.6),
    };
    let mut phases = Vec::new();
    for _ in 0..16 {
        phases.extend([leg(60, 0.000_02), leg(30, -0.000_012)]);
    }
    phases
}

/// The records of every second of `events`, the state remembering the
/// votes of each one before the next.
fn replay(text: &str) -> Vec<Measurement> {
    let keys = crate::fixtures::settings(text);
    let mut state = RollingState::new(&keys);
    let evidence = EvidenceSnapshot::unavailable();
    let (mut records, mut decided) = (Vec::new(), None);
    for (event, market) in phased(1.0, &stepping()) {
        if state.apply(&event, &market) != crate::Applied::Taken {
            continue;
        }
        let second = event.exchange_time_us() / 1_000_000;
        if decided == Some(second) {
            continue;
        }
        decided = Some(second);
        let received = event.received_time_us();
        let input = DecisionInput::freeze_rolling(&market, &evidence, &state, received, &keys);
        if let Some(record) = measure(&input, &keys) {
            state.remember_votes(&record);
            records.push(record);
        }
    }
    records
}

/// The vote of `PIECE` at the end of eleven flat minutes and a sharp
/// last half minute up, with the state holding `held` for it.
fn concentrated_rise(text: &str, held: Option<Direction>) -> Option<Direction> {
    let keys = crate::fixtures::settings(text);
    let mut state = RollingState::new(&keys);
    let evidence = EvidenceSnapshot::unavailable();
    let flat = Phase {
        seconds: 660,
        drift: 0.0,
        queues: (3.0, 3.0),
        trades: (0.6, 0.6),
    };
    let jump = Phase {
        seconds: 30,
        drift: 0.000_1,
        ..flat
    };
    let mut last = None;
    for (event, market) in phased(1.0, &[flat, jump]) {
        if state.apply(&event, &market) == crate::Applied::Taken {
            last = Some((event, market));
        }
    }
    let (event, market) = last.unwrap();
    if let Some(side) = held {
        state.held = crate::HeldVotes(vec![(PIECE, side)]);
    }
    let received = event.received_time_us();
    let input = DecisionInput::freeze_rolling(&market, &evidence, &state, received, &keys);
    let record = measure(&input, &keys).unwrap();
    let read = record
        .evidence()
        .iter()
        .find(|read| read.piece() == PIECE)?;
    read.vote_at(record.instant_us())
}

#[test]
fn a_held_side_survives_a_move_that_is_not_spread_over_the_window() {
    let base = "direction.mode = measure";
    // Concentrated at the end of the window, the rise starts no vote.
    assert_eq!(concentrated_rise(base, None), None);
    let on = format!("{base}\nfusion.hold_slow_votes = true");
    assert_eq!(concentrated_rise(&on, None), None);
    // Held from before, it keeps its side; the other side lets go.
    assert_eq!(
        concentrated_rise(&on, Some(Direction::Up)),
        Some(Direction::Up)
    );
    assert_eq!(concentrated_rise(&on, Some(Direction::Down)), None);
    // Off, nothing is held.
    assert_eq!(concentrated_rise(base, Some(Direction::Up)), None);
}

#[test]
fn the_state_remembers_only_slow_pieces_that_voted() {
    let records = replay("direction.mode = measure");
    let mut state = RollingState::new(&crate::fixtures::settings("direction.mode = measure"));
    let voted = records
        .iter()
        .rev()
        .find(|record| {
            let read = record.evidence().iter().find(|read| read.piece() == PIECE);
            read.and_then(|read| read.vote_at(record.instant_us()))
                .is_some()
        })
        .expect("a thesis vote");
    state.remember_votes(voted);
    assert_eq!(state.held().side(PIECE), Some(Direction::Up));
    assert_eq!(state.held().side("ofi"), None, "a fast piece is never held");
}
