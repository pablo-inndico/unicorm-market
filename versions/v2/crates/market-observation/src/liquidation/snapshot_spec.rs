use super::*;
use crate::liquidation::{LiquidationOrderSide, LiquidationReducer};
use crate::{LimitationCode as L, ObservationAvailability as A};

fn populated() -> LiquidationObservationSnapshot {
    let (details, header) = crate::liquidation_spec::fact();
    let mut reducer = LiquidationReducer::new(10_000_000, 4).unwrap();
    reducer.apply(details, header);
    LiquidationObservationSnapshot {
        schema_version: 1,
        settings_revision: header.sample.source.settings_revision,
        settings_fingerprint: header.sample.source.settings_fingerprint,
        owner_generation: header.sample.source.source_generation,
        latest: Some(LiquidationSnapshotFact {
            details,
            sample: header.sample,
            limitations: header.limitations,
        }),
        window: reducer.view(),
    }
}

#[test]
fn valid_public_snapshot_preserves_fixed_direct_and_side_identity() {
    let value = populated();
    assert!(value.is_valid());
    let latest = value.latest.unwrap();
    assert!(latest.details.matches_header(&latest.header()));
    assert_eq!(value.window.sides[0].side, LiquidationOrderSide::Buy);
    assert_eq!(value.window.sides[1].side, LiquidationOrderSide::Sell);
    assert_eq!(value.window.availability, A::Partial);
    assert!(
        value
            .window
            .limitations
            .contains(L::PartialProviderCoverage)
    );
    assert!(
        crate::ObservationSnapshot::empty(1, 2, 3)
            .liquidation
            .is_none()
    );
}

#[test]
fn cold_and_bound_empty_stale_are_distinct_valid_shapes() {
    let mut value = populated();
    let mut reducer = LiquidationReducer::new(10_000_000, 4).unwrap();
    value.window = reducer.view();
    value.latest = None;
    value.owner_generation = 0;
    assert!(value.is_valid());
    assert_eq!(value.window.availability, A::Warming);
    let original = populated();
    let latest = original.latest.unwrap();
    reducer.apply(latest.details, latest.header());
    reducer.advance(latest.sample.receive_time_us + 10_000_000);
    value = original;
    value.window = reducer.view();
    assert!(value.is_valid());
    assert_eq!(value.window.retained_samples, 0);
    assert_eq!(value.window.availability, A::Stale);
    assert!(
        value.latest.is_some(),
        "expiry does not invent a newer input"
    );
}

#[test]
fn populated_snapshot_refuses_hidden_values_counts_and_foreign_identity() {
    let original = populated();
    for mutation in 0..9 {
        let mut value = original;
        match mutation {
            0 => value.schema_version = 2,
            1 => value.window.limitations = LimitationSet::default(),
            2 => value.window.sides.swap(0, 1),
            3 => value.window.retained_samples += 1,
            4 => value.settings_fingerprint ^= 1,
            5 => value.owner_generation += 1,
            6 => value.window.sides[1].notional = Some(f64::NAN),
            7 => value.window.availability = A::Stale,
            _ => value.latest.as_mut().unwrap().sample.receive_time_us += 1,
        }
        assert!(!value.is_valid(), "malformed mutation {mutation}");
    }
}

#[test]
fn side_quality_preserves_notional_only_for_valid_rate_failure() {
    let mut value = populated();
    let side = &mut value.window.sides[1];
    side.limitations.insert(L::ArithmeticOverflow);
    side.intensity = None;
    assert!(
        value.is_valid(),
        "rate overflow does not hide valid notional"
    );
    value.window.sides[1].intensity = Some(1.0);
    assert!(!value.is_valid(), "overflow cannot retain rate authority");
    value = populated();
    value.window.sides[1].limitations.insert(L::AdmissionLoss);
    assert!(!value.is_valid(), "side loss cannot retain numbers");
    value.window.sides[1].notional = None;
    value.window.sides[1].intensity = None;
    assert!(value.is_valid());
}

#[test]
fn common_loss_and_staleness_cannot_keep_partial_availability_without_numbers() {
    let mut value = populated();
    for code in [L::StaleInput, L::AdmissionLoss] {
        value.window.limitations.insert(code);
        for side in &mut value.window.sides {
            side.limitations.insert(code);
            side.notional = None;
            side.intensity = None;
        }
        assert!(
            !value.is_valid(),
            "partial state contradicts common {code:?}"
        );
    }
    value.window.availability = A::Unavailable;
    assert!(value.is_valid());
}

#[test]
fn cold_unavailable_needs_a_common_blocking_reason() {
    let mut value = populated();
    value.window = LiquidationReducer::new(10_000_000, 4).unwrap().view();
    value.latest = None;
    value.owner_generation = 0;
    value.window.availability = A::Unavailable;
    assert!(!value.is_valid());
    value.window.limitations.insert(L::SourceUnavailable);
    for side in &mut value.window.sides {
        side.limitations.insert(L::SourceUnavailable);
    }
    assert!(value.is_valid());
}

#[test]
fn one_retained_snapshot_cannot_claim_positive_span_or_intensity() {
    let mut value = populated();
    value.window.first_receive_time_us = value.window.last_receive_time_us.map(|time| time - 1);
    value.window.covered_span_us = 1;
    for side in &mut value.window.sides {
        side.limitations = LimitationSet::from_codes(
            side.limitations
                .iter()
                .filter(|code| *code != L::ZeroDenominator),
        );
        if side.samples > 0 {
            side.intensity = Some(1.0);
        }
    }
    assert!(!value.is_valid());
}

#[test]
fn arithmetic_rejected_latest_may_follow_the_one_retained_contribution() {
    let mut value = populated();
    let mut latest = value.latest.unwrap();
    let mut reducer = LiquidationReducer::new(10_000_000, 4).unwrap();
    reducer.apply(latest.details, latest.header());
    latest.sample.receive_time_us += 1;
    latest.details.average_price = f64::MAX;
    latest.details.original_quantity = 2.0;
    latest.details.filled_quantity = 2.0;
    assert_eq!(
        reducer.apply(latest.details, latest.header()),
        crate::liquidation::LiquidationApplyOutcome::RejectedArithmetic,
    );
    value.latest = Some(latest);
    value.window = reducer.view();
    assert_eq!(value.window.retained_samples, 1);
    assert_eq!(value.window.covered_span_us, 0);
    assert!(value.window.last_input_receive_time_us > value.window.last_receive_time_us);
    assert!(value.is_valid());
}
