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

#[test]
fn the_log_keeps_only_its_capacity_dropping_the_oldest_and_skips_what_cannot_be_scored() {
    use crate::DecisionInput;
    use crate::input_spec::{evidence, market};
    let settings = settings("direction.mode = measure\ndirection.log_capacity = 16");
    let mut log = DecisionLog::new(&settings);
    for step in 0..20_u64 {
        let mut market = market();
        market.last_exchange_time_us = T0 + step;
        let input = DecisionInput::freeze(&market, &evidence(), T0 + 50_000, &settings);
        assert!(log.record(&crate::measure(&input, &settings).unwrap()));
    }
    let kept: Vec<u64> = log.fused().iter().map(|decision| decision.at_us).collect();
    assert_eq!(kept, (4..20).map(|step| T0 + step).collect::<Vec<_>>());

    let stale = DecisionInput::freeze(&market(), &evidence(), T0 + 9_000_000, &settings);
    assert!(!log.record(&crate::measure(&stale, &settings).unwrap()));
    assert_eq!(log.len(), 16);
}
