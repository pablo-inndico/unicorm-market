//! The log keeps what the scoreboard needs and nothing else.
use v2_entry_signals::{Direction, RecordedDecision};

use crate::edge_spec::T0;
use crate::input_spec::settings;
use crate::measure_spec::measured;
use crate::{DecisionLog, Measurement};

fn record() -> Measurement {
    measured("direction.mode = measure").unwrap()
}

#[test]
fn a_measurement_is_logged_as_the_fused_call_and_as_each_piece_vote() {
    let mut log = DecisionLog::new(&settings("direction.mode = measure"));
    assert!(log.record(&record()));
    let decision = |side| RecordedDecision {
        at_us: T0,
        reference_price: 100.0,
        side,
    };
    assert_eq!(log.fused(), [decision(None)]);
    assert_eq!(
        log.piece("trade_imbalance"),
        [decision(Some(Direction::Up))]
    );
    assert_eq!(log.piece("no_such_piece"), [decision(None)]);
    assert_eq!(log.len(), 1);
}
