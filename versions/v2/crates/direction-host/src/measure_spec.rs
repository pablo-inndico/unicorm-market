//! One immutable measurement record per decision instant.
use v2_entry_signals::NoTrade;

use crate::edge_spec::T0;
use crate::input_spec::{evidence, market, settings};
use crate::{Call, DecisionInput, Measurement, NoCall, measure};

const NOW: u64 = T0 + 50_000;

pub(crate) fn measured(text: &str) -> Option<Measurement> {
    let settings = settings(text);
    measure(
        &DecisionInput::freeze(&market(), &evidence(), NOW, &settings),
        &settings,
    )
}

#[test]
fn nothing_is_produced_unless_the_mode_is_measure() {
    assert_eq!(measured(""), None);
    assert_eq!(measured("direction.mode = off"), None);
    assert!(measured("direction.mode = measure").is_some());
}
