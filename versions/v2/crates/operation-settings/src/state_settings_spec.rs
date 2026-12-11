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

#[test]
fn liquidity_sensitivity_has_a_piece_section_with_the_v1_scale() {
    assert!(rendered("piece_liquidity_sensitivity.saturation = 1.0"));
    let key = "piece_liquidity_sensitivity.threshold";
    assert_eq!(
        rejected("piece_liquidity_sensitivity.threshold = 0"),
        out_of_range(key)
    );
}

#[test]
fn the_state_classifier_keeps_the_v1_thresholds_as_bounded_keys() {
    for line in [
        "gauge_market_state.price_discovery_bps = 4.0",
        "gauge_market_state.pressure_depth_ratio = 1.2",
        "gauge_market_state.pressure_response_bps = 1.0",
        "gauge_market_state.continuation_response_bps = 1.5",
        "gauge_market_state.exhaustion_response_bps = 0.5",
        "gauge_market_state.bias_microprice_bps = 0.5",
    ] {
        assert!(rendered(line), "{line}");
    }
    let key = "gauge_market_state.pressure_depth_ratio";
    assert_eq!(
        rejected("gauge_market_state.pressure_depth_ratio = 1"),
        out_of_range(key)
    );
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
