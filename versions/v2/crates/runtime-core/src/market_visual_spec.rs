use super::*;
use crate::{BookDepth, ContextAggregator, ContextWindowPolicy};

fn market(validity: BookValidity, sequence: u64) -> MarketStateSnapshot {
    MarketStateSnapshot {
        symbol: "BTCUSDT".to_owned(),
        depth: BookDepth::L5,
        validity,
        last_update_id: sequence,
        last_exchange_time_us: sequence,
        bids: vec![
            BookLevel {
                price: 100.0,
                quantity: 2.0,
            },
            BookLevel {
                price: 99.0,
                quantity: 3.0,
            },
        ]
        .into(),
        asks: vec![
            BookLevel {
                price: 101.0,
                quantity: 1.0,
            },
            BookLevel {
                price: 102.0,
                quantity: 4.0,
            },
        ]
        .into(),
        gap_count: u64::from(validity == BookValidity::GapDetected),
        update_count: sequence,
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn projector_coalesces_fast_input_and_keeps_fixed_memory() {
    let mut projector = MarketVisualProjector::new(120_000_000, 2);
    let context =
        ContextAggregator::unavailable(ContextWindowPolicy::from_operation_horizon(600_000_000));
    for index in 0..10_000 {
        projector.update(
            index * 10_000,
            index * 10_000,
            &market(BookValidity::Valid, index + 1),
            Some(100.0 + index as f64 / 10_000.0),
            Some(100.5),
            &context.snapshot(),
        );
    }
    let snapshot = projector.snapshot();
    assert!(snapshot.price_series.len() <= 480);
    assert!(snapshot.price_series.len() < 500);
    assert_eq!(snapshot.bids.len(), 2);
    assert_eq!(snapshot.asks.len(), 2);
}

#[test]
fn projector_publishes_cumulative_quote_depth_and_referenced_change() {
    let mut projector = MarketVisualProjector::new(120_000_000, 2);
    let context =
        ContextAggregator::unavailable(ContextWindowPolicy::from_operation_horizon(600_000_000));
    projector.update(
        1_000_000,
        900_000,
        &market(BookValidity::Valid, 1),
        Some(100.0),
        Some(100.25),
        &context.snapshot(),
    );
    projector.update(
        121_000_000,
        120_900_000,
        &market(BookValidity::Valid, 2),
        Some(101.0),
        Some(101.25),
        &context.snapshot(),
    );
    let snapshot = projector.snapshot();
    assert_eq!(snapshot.reference_window_us, 120_000_000);
    assert_eq!(snapshot.source_timestamp_us, 120_900_000);
    assert!((snapshot.price_change_bps.expect("change") - 100.0).abs() < 1e-9);
    assert_eq!(snapshot.bids[0].cumulative_quote, 200.0);
    assert_eq!(snapshot.bids[1].cumulative_quote, 497.0);
    assert_eq!(snapshot.asks[1].cumulative_quote, 509.0);
}

#[test]
fn projector_preserves_last_values_but_marks_gap_authority() {
    let mut projector = MarketVisualProjector::new(120_000_000, 2);
    let context =
        ContextAggregator::unavailable(ContextWindowPolicy::from_operation_horizon(600_000_000));
    projector.update(
        1_000_000,
        900_000,
        &market(BookValidity::Valid, 1),
        Some(100.0),
        None,
        &context.snapshot(),
    );
    projector.update(
        2_000_000,
        1_900_000,
        &market(BookValidity::GapDetected, 1),
        Some(100.0),
        None,
        &context.snapshot(),
    );
    let snapshot = projector.snapshot();
    assert_eq!(snapshot.book_validity, BookValidity::GapDetected);
    assert_eq!(snapshot.last_trade_price, Some(100.0));
    assert_eq!(snapshot.bids.len(), 2);
}
