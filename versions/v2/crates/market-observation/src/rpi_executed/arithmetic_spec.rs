use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn trade(sequence: u64, time: u64, total: f64, non: Option<f64>) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence,
        receive_time_us: time,
        total_quantity: total,
        non_rpi_quantity: non,
    }
}

#[test]
fn multiscale_expiry_preserves_the_smallest_remaining_quantity() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    for input in [
        trade(1, 1, 1e16, Some(0.0)),
        trade(2, 2, 1.0, Some(0.0)),
        trade(3, 3, f64::from_bits(1), Some(0.0)),
        trade(4, 101, 0.0, Some(0.0)),
        trade(5, 102, 0.0, Some(0.0)),
    ] {
        assert_eq!(reducer.apply(input), RpiReducerOutcome::Applied);
    }
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.total_quantity.to_bits(), 1);
    assert_eq!(snapshot.quantity.value.map(f64::to_bits), Some(1));
    assert_eq!(snapshot.share.value, Some(1.0));
}

#[test]
fn retained_overflow_gap_is_partial_at_a_saturated_unix_deadline() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(trade(1, u64::MAX - 1, f64::MAX, Some(f64::MAX / 2.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        reducer.apply(trade(2, u64::MAX, f64::MAX, Some(f64::MAX / 2.0))),
        RpiReducerOutcome::AppliedOverflow
    );
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.retained_samples, 2);
    assert_eq!(snapshot.non_rpi_covered_samples, 1);
    assert_eq!(snapshot.quantity.value, None);
    assert_eq!(snapshot.share.value, None);
    assert_eq!(
        snapshot.quantity.availability,
        ObservationAvailability::Partial
    );
    assert!(
        snapshot
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
}

#[test]
fn new_live_metrics_and_domain_state_identify_exact_arithmetic() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.high_rate_queue_capacity = 1;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let window = settings
        .candidate()
        .operation_profile()
        .policy
        .fast_window_us;
    let mut reducer = RpiExecutedReducer::new(window, 32).unwrap();
    reducer.apply(trade(1, 1, 2.0, Some(1.0)));
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.quantity.identity.formula.code(), 11);
    assert_eq!(snapshot.share.identity.formula.code(), 10);
    assert_eq!(
        reducer
            .begin_continuation(&settings, 1)
            .unwrap()
            .header()
            .schema_version,
        2
    );
}

#[test]
fn partial_provider_coverage_does_not_hide_a_wrong_retained_subtotal() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    for input in [
        trade(1, 1, 1e16, None),
        trade(2, 2, 1.0, Some(0.0)),
        trade(3, 101, 0.5, None),
    ] {
        assert_eq!(reducer.apply(input), RpiReducerOutcome::Applied);
    }
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.total_quantity, 1.5);
    assert_eq!(snapshot.quantity.value, None);
    assert!(
        snapshot
            .quantity
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
    );
}

#[test]
fn ordinary_expiring_values_match_an_independent_integer_window_oracle() {
    let mut reducer = RpiExecutedReducer::new(64, 128).unwrap();
    for n in 1_u64..=500 {
        let total = n % 9 + 1;
        let non = n % 3;
        assert_eq!(
            reducer.apply(trade(n, n, total as f64, Some(non as f64))),
            RpiReducerOutcome::Applied
        );
        let indices = n.saturating_sub(63).max(1)..=n;
        let expected_total: u64 = indices.clone().map(|i| i % 9 + 1).sum();
        let expected_rpi: u64 = indices.map(|i| i % 9 + 1 - i % 3).sum();
        let snapshot = reducer.snapshot();
        assert_eq!(snapshot.total_quantity, expected_total as f64);
        assert_eq!(snapshot.quantity.value, Some(expected_rpi as f64));
        assert_eq!(
            snapshot.share.value,
            Some(expected_rpi as f64 / expected_total as f64)
        );
    }
}
