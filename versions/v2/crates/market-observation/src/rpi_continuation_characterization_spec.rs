//! Live rolling arithmetic regressions and preserved lifecycle behavior.
use crate::{
    BoundedReducer, LimitationCode, ObservationAvailability, RpiExecutedReducer, RpiExecutedTrade,
    RpiReducerOutcome,
};

fn trade(sequence: u64, time: u64, total: f64, non_rpi: Option<f64>) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence,
        receive_time_us: time,
        total_quantity: total,
        non_rpi_quantity: non_rpi,
    }
}

#[test]
fn expiry_preserves_small_retained_total_and_a_valid_fraction() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    for input in [
        trade(1, 1, 1e16, Some(1e16)),
        trade(2, 2, 1.0, Some(0.0)),
        trade(3, 101, 0.5, Some(0.5)),
    ] {
        assert_eq!(reducer.apply(input), RpiReducerOutcome::Applied);
    }
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.total_quantity.to_bits(), 1.5f64.to_bits());
    assert_eq!(snapshot.quantity.value.unwrap().to_bits(), 1.0f64.to_bits());
    assert_eq!(
        snapshot.share.value.unwrap().to_bits(),
        (2.0f64 / 3.0).to_bits()
    );
    assert_eq!(
        snapshot.share.availability,
        ObservationAvailability::Authoritative
    );
}

#[test]
fn expiry_keeps_both_small_quantities_and_the_next_eviction_is_exact() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    for value in [
        trade(1, 1, 1.0e16, Some(5.0e15)),
        trade(2, 2, 1.0, Some(0.5)),
        trade(3, 3, 1.0, Some(0.5)),
        trade(4, 101, 0.0, Some(0.0)),
    ] {
        assert_eq!(reducer.apply(value), RpiReducerOutcome::Applied);
    }
    let fenced = reducer.snapshot();
    assert_eq!(fenced.retained_samples, 3);
    assert_eq!(fenced.total_quantity.to_bits(), 2.0_f64.to_bits());
    assert_eq!(fenced.quantity.value.unwrap().to_bits(), 1.0_f64.to_bits());
    assert_eq!(fenced.share.value, Some(0.5));
    assert_eq!(
        reducer.apply(trade(5, 102, 0.0, Some(0.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        reducer.snapshot().total_quantity.to_bits(),
        1.0_f64.to_bits()
    );
    assert_eq!(
        reducer.snapshot().quantity.value.unwrap().to_bits(),
        0.5_f64.to_bits()
    );
}

#[test]
fn arithmetic_placeholder_is_not_a_missing_provider_quantity() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(trade(1, 1, f64::MAX, Some(f64::MAX / 2.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        reducer.apply(trade(2, 2, f64::MAX, Some(f64::MAX / 2.0))),
        RpiReducerOutcome::AppliedOverflow
    );
    let overflow = reducer.snapshot();
    assert_eq!(overflow.retained_samples, 2);
    assert_eq!(overflow.non_rpi_covered_samples, 1);
    assert!(
        overflow
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    assert!(
        !overflow
            .quantity
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
    );
    reducer.apply(trade(3, 101, 0.0, Some(0.0)));
    assert!(
        reducer
            .snapshot()
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    reducer.apply(trade(4, 102, 0.0, Some(0.0)));
    let after = reducer.snapshot();
    assert!(
        !after
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    assert!(
        !after
            .quantity
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
    );
    assert_eq!(after.non_rpi_covered_samples, 2);
    assert_eq!(after.quantity.value.unwrap().to_bits(), 0.0_f64.to_bits());
}

#[test]
fn equal_receive_time_is_accepted_but_sequence_and_time_rejections_do_not_evict_state() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    reducer.apply(trade(1, 10, 4.0, Some(3.0)));
    assert_eq!(
        reducer.apply(trade(2, 10, 4.0, Some(3.0))),
        RpiReducerOutcome::Applied
    );
    let before = reducer.snapshot();
    for input in [trade(2, 1_000, 1.0, Some(0.0)), trade(3, 9, 1.0, Some(0.0))] {
        assert_eq!(reducer.apply(input), RpiReducerOutcome::RejectedOrder);
        assert_eq!(reducer.snapshot(), before);
    }
    for input in [
        trade(3, 1_000, f64::NAN, None),
        trade(3, 1_000, 1.0, Some(2.0)),
    ] {
        assert_eq!(reducer.apply(input), RpiReducerOutcome::RejectedInvalid);
        assert_eq!(reducer.snapshot(), before);
    }
}

#[test]
fn cutoff_is_inclusive_and_capacity_loss_deadline_uses_the_evicted_fact_time() {
    let mut reducer = RpiExecutedReducer::new(100, 2).unwrap();
    reducer.apply(trade(1, 5, 4.0, Some(3.0)));
    reducer.apply(trade(2, 6, 4.0, Some(3.0)));
    reducer.apply(trade(3, 7, 4.0, Some(3.0)));
    assert!(
        reducer
            .snapshot()
            .quantity
            .limitations
            .contains(LimitationCode::ReducerCapacityLoss)
    );
    reducer.apply(trade(4, 106, 0.0, Some(0.0)));
    let snapshot = reducer.snapshot();
    assert_eq!(
        snapshot.retained_samples, 2,
        "time6 expires at cutoff6, time7 remains"
    );
    assert_eq!(snapshot.total_quantity.to_bits(), 4.0_f64.to_bits());
    assert!(
        !snapshot
            .quantity
            .limitations
            .contains(LimitationCode::ReducerCapacityLoss)
    );
}

#[test]
fn missing_provider_state_expires_separately_and_zero_total_is_not_zero_share_authority() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    reducer.apply(trade(1, 1, 2.0, None));
    assert!(
        reducer
            .snapshot()
            .quantity
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
    );
    reducer.apply(trade(2, 101, 0.0, Some(0.0)));
    let snapshot = reducer.snapshot();
    assert_eq!(
        snapshot.quantity.availability,
        ObservationAvailability::Authoritative
    );
    assert_eq!(
        snapshot.quantity.value.unwrap().to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        snapshot.share.availability,
        ObservationAvailability::Partial
    );
    assert!(snapshot.share.value.is_none());
}

#[test]
fn reset_and_deep_clone_preserve_independent_next_transition_semantics() {
    let mut original = RpiExecutedReducer::new(100, 3).unwrap();
    for sequence in 1..=3 {
        original.apply(trade(sequence, sequence, 3.0, Some(2.0)));
    }
    let before = original.snapshot();
    let mut cloned = original.clone();
    cloned.apply(trade(4, 4, 4.0, Some(2.0)));
    assert_eq!(
        original.snapshot(),
        before,
        "clone must not share mutable contributions"
    );
    cloned.reset();
    assert_eq!(cloned.snapshot().retained_samples, 0);
    assert_eq!(
        cloned.snapshot().quantity.availability,
        ObservationAvailability::Warming
    );
    assert_eq!(
        cloned.apply(trade(1, 1, 1.0, Some(0.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        original.apply(trade(1, 1, 1.0, Some(0.0))),
        RpiReducerOutcome::RejectedOrder
    );
    assert_eq!(original.snapshot(), before);
}
