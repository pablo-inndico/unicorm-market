//! The market route's idle bound relies on `markPrice@1s`; a route without it
//! may be legitimately quiet (liquidations alone) and must not churn.
use super::{AdapterSubscription, FuturesStreamRoute, route_config};

fn market(subscriptions: &[AdapterSubscription]) -> v2_market_data_binance::AdapterConfig {
    route_config(
        FuturesStreamRoute::Market,
        subscriptions,
        "BTCUSDT",
        8,
        250_000,
        1,
        1,
    )
    .expect("market route")
}

#[test]
fn a_market_route_with_mark_price_keeps_its_idle_bound() {
    let config = market(&[AdapterSubscription::Trades, AdapterSubscription::MarkPrice]);
    assert!(config.stream_idle_limit.is_some());
}

#[test]
fn a_market_route_without_mark_price_has_no_idle_bound() {
    let config = market(&[AdapterSubscription::Liquidations]);
    assert_eq!(config.stream_idle_limit, None);
}
