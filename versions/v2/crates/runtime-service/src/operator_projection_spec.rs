use super::*;
use std::{thread, time::Duration};
use v2_runtime_core::{
    BookDepth, BookLevel, BookValidity, ContextAggregator, ContextWindowPolicy,
    MarketObservationKind, MarketStateSnapshot,
};

fn observation() -> MarketObservationSnapshot {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let market = MarketStateSnapshot {
        symbol: "BTCUSDT".to_owned(),
        depth: BookDepth::L1,
        validity: BookValidity::Valid,
        last_update_id: 7,
        last_exchange_time_us: 4_900_000,
        bids: vec![BookLevel {
            price: 100.0,
            quantity: 2.0,
        }]
        .into(),
        asks: vec![BookLevel {
            price: 101.0,
            quantity: 1.0,
        }]
        .into(),
        gap_count: 0,
        update_count: 1,
        ..MarketStateSnapshot::default()
    };
    let mut context = ContextAggregator::unavailable(policy);
    let context = context.update(5_000_000, &market, None);
    MarketObservationSnapshot {
        kind: MarketObservationKind::Event,
        observed_at_us: 5_000_000,
        source_timestamp_us: 4_900_000,
        market,
        context,
        last_trade_price: Some(100.5),
        mark_price: None,
        reference_window_us: policy.fast_window_us,
        visible_depth: 1,
    }
}

#[test]
fn worker_projects_reused_market_observation_off_the_canonical_path() {
    let projection = OperatorProjection::start();
    projection.try_publish(observation());
    for _ in 0..50 {
        let snapshot = projection.snapshot();
        if snapshot.revision > 0 {
            assert_eq!(snapshot.last_trade_price, Some(100.5));
            assert_eq!(snapshot.mid_price, Some(100.5));
            assert_eq!(snapshot.last_sequence, 7);
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("operator projection did not publish within the bounded test window");
}
