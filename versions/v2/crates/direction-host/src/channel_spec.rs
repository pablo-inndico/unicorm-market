//! The local channel reaches the record as one Thesis piece, only when
//! the operator switched it on.
use v2_entry_signals::{Direction, HorizonRole};

use crate::fixtures::{Phase, phased};
use crate::rolling_spec::replay_events;

/// Two minutes up and two minutes down, 20 bps each way, for 42 minutes,
/// ending at the low edge.
fn swinging() -> Vec<Phase> {
    let leg = |drift| Phase {
        seconds: 120,
        drift,
        queues: (3.0, 3.0),
        trades: (0.6, 0.6),
    };
    let mut phases = Vec::new();
    for _ in 0..10 {
        phases.extend([leg(0.000_016_7), leg(-0.000_016_7)]);
    }
    phases.extend([leg(0.000_016_7), leg(-0.000_016_7)]);
    phases
}

#[test]
fn at_the_low_edge_of_a_channel_the_channel_piece_votes_up_as_a_thesis() {
    let events = phased(1.0, &swinging());
    let last = 22 * 120 - 1;
    let text = "direction.mode = measure\nchannel.enabled = true";
    let (records, _) = replay_events(text, &events, last);
    let record = records.last().unwrap();
    let channel = record
        .evidence()
        .iter()
        .find(|read| read.piece() == "channel_edge")
        .expect("the channel piece is fed");
    assert_eq!(channel.role(), HorizonRole::Thesis);
    let now = channel.observed_at_us();
    assert_eq!(channel.vote_at(now), Some(Direction::Up));
}

#[test]
fn switched_off_the_channel_feeds_no_piece() {
    let events = phased(1.0, &swinging());
    let last = 22 * 120 - 1;
    let (records, _) = replay_events("direction.mode = measure", &events, last);
    let record = records.last().unwrap();
    let fed = record
        .evidence()
        .iter()
        .any(|read| read.piece() == "channel_edge");
    assert!(!fed);
}
