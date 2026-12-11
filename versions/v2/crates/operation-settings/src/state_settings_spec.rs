#![cfg(test)]
//! The V1 state measures read every constant from bounded keys.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

fn rendered(line: &str) -> bool {
    OperationCandidate::default().render().contains(line)
}

#[test]
fn transition_pressure_keeps_the_v1_weights_as_bounded_keys() {
    for line in [
        "gauge_transition_pressure.response_scale_bps = 2.0",
        "gauge_transition_pressure.continuation_persistence = 0.5",
        "gauge_transition_pressure.exhaustion_fragility = 0.45",
        "gauge_transition_pressure.failed_adverse = 0.4",
    ] {
        assert!(rendered(line), "{line}");
    }
    let key = "gauge_transition_pressure.failed_adverse";
    assert_eq!(
        rejected("gauge_transition_pressure.failed_adverse = 1.5"),
        out_of_range(key)
    );
}
