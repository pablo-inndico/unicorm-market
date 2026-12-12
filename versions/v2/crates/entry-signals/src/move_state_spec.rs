#![cfg(test)]
//! The state of the move is symmetric, reaches every label and never
//! names a side of its own.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use super::{MoveLabel, MoveReading, MoveState, move_state};
use crate::Direction;

fn settings() -> Arc<OperationSnapshot> {
    OperationCandidate::default().accept(1).unwrap()
}

fn state(reading: MoveReading) -> MoveState {
    move_state(reading, &settings())
}

/// A move up with every short reading scaled by its own factor.
fn up(shock: f64, withdrawal: f64, flow: f64) -> MoveReading {
    MoveReading {
        thesis: Some(0.5),
        trend: None,
        shock: Some(shock),
        withdrawal: Some(withdrawal),
        flow: Some(flow),
        excitation: None,
    }
}

fn mirrored(reading: MoveReading) -> MoveReading {
    let flip = |value: Option<f64>| value.map(|value| -value);
    MoveReading {
        thesis: flip(reading.thesis),
        trend: flip(reading.trend),
        shock: flip(reading.shock),
        withdrawal: flip(reading.withdrawal),
        flow: flip(reading.flow),
        excitation: flip(reading.excitation),
    }
}

fn near(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-12, "{left} is not {right}");
}

#[test]
fn readings_with_the_move_say_it_continues() {
    let state = state(up(0.3, 0.6, 0.6));
    assert_eq!(state.label(), MoveLabel::Continues);
    assert_eq!(state.direction(), Some(Direction::Up));
    near(state.with(), 0.5);
    near(state.against(), 0.0);
    assert_eq!(state.settings_fingerprint(), settings().fingerprint());
}

#[test]
fn readings_against_the_move_say_it_deteriorates_while_the_flow_holds() {
    // against = (0.9 + 0.6) / 3 = 0.5, but the flow still goes with it.
    let falling = state(up(-0.9, -0.6, 0.2));
    assert_eq!(falling.label(), MoveLabel::Deteriorates);
    near(falling.against(), 0.5);
    // Just under the threshold it is not a deterioration.
    assert_eq!(state(up(-0.3, -0.2, 0.0)).label(), MoveLabel::Neutral);
}

#[test]
fn readings_against_the_move_with_the_flow_turned_say_it_reverts() {
    let turned = state(up(-0.9, -0.6, -0.5));
    assert_eq!(turned.label(), MoveLabel::Reverts);
    assert_eq!(turned.direction(), Some(Direction::Up));
    // The flow turned but too little stands against the move.
    assert_eq!(state(up(0.0, -0.3, -0.6)).label(), MoveLabel::Deteriorates);
}

#[test]
fn no_thesis_side_or_no_reading_is_neutral_and_names_no_side() {
    let no_thesis = MoveReading {
        thesis: None,
        ..up(0.9, 0.9, 0.9)
    };
    let flat = MoveReading {
        thesis: Some(0.0),
        ..up(0.9, 0.9, 0.9)
    };
    let alone = MoveReading {
        thesis: Some(0.5),
        ..MoveReading::default()
    };
    for reading in [no_thesis, flat, MoveReading::default()] {
        assert_eq!(state(reading).label(), MoveLabel::Neutral);
        assert_eq!(state(reading).direction(), None);
    }
    assert_eq!(state(alone).label(), MoveLabel::Neutral);
    assert_eq!(state(alone).direction(), Some(Direction::Up));
}

#[test]
fn a_mirrored_reading_gives_the_same_state_of_the_mirrored_move() {
    for reading in [up(0.3, 0.6, 0.6), up(-0.9, -0.6, 0.2), up(-0.9, -0.6, -0.5)] {
        let (one, other) = (state(reading), state(mirrored(reading)));
        assert_eq!(one.label(), other.label());
        assert_eq!(other.direction(), Some(Direction::Down));
        near(one.with(), other.with());
        near(one.against(), other.against());
        assert_eq!(state(reading), one);
    }
}

#[test]
fn a_reading_outside_its_range_is_treated_as_absent() {
    let broken = MoveReading {
        shock: Some(f64::NAN),
        excitation: Some(1.5),
        ..up(0.0, 0.6, 0.6)
    };
    let state = state(broken);
    near(state.with(), 0.6);
    assert_eq!(state.label(), MoveLabel::Continues);
}
