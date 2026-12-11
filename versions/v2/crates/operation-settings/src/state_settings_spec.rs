#![cfg(test)]
//! The fitted pieces read every constant from bounded keys.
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
fn the_fitted_hawkes_piece_states_its_sample_and_its_stationarity_bound() {
    for line in [
        "piece_hawkes.min_events = 200",
        "piece_hawkes.em_iterations = 100",
        "piece_hawkes.min_branching = 0.15",
        "piece_hawkes.max_branching = 0.99",
    ] {
        assert!(rendered(line), "{line}");
    }
    let key = "piece_hawkes.max_branching";
    assert_eq!(
        rejected("piece_hawkes.max_branching = 1"),
        out_of_range(key)
    );
    let key = "piece_hawkes.min_events";
    assert_eq!(rejected("piece_hawkes.min_events = 19"), out_of_range(key));
}
