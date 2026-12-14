//! A full queue loses evidence. The loss is counted per event kind so a
//! consumer knows which evidence is incomplete, not only that something was.
use std::sync::mpsc::sync_channel;

use v2_runtime_core::{MarkPriceEvent, MarketEvent, TradeEvent};

use crate::{
    AdapterConfig, AdapterDrops, AdapterTelemetry, AggregateTradeCompanionDisposition,
    BinancePublicAdapter, ParsedFuturesEvent, PublicationAdmission, publish_futures_event,
};

fn parsed(event: MarketEvent) -> ParsedFuturesEvent {
    ParsedFuturesEvent {
        source_time: None,
        mark: None,
        event,
        companion: AggregateTradeCompanionDisposition::NotApplicable,
        liquidation: None,
    }
}

fn trade() -> ParsedFuturesEvent {
    parsed(MarketEvent::Trade(TradeEvent {
        symbol: "BTCUSDT".to_owned(),
        trade_id: 1,
        price: 100.0,
        quantity: 1.0,
        exchange_time_us: 1,
        received_time_us: 2,
    }))
}

fn mark() -> ParsedFuturesEvent {
    parsed(MarketEvent::MarkPrice(MarkPriceEvent {
        symbol: "BTCUSDT".to_owned(),
        mark_price: 100.0,
        exchange_time_us: 1,
        received_time_us: 2,
    }))
}

#[test]
fn drops_on_a_full_queue_are_counted_per_event_kind() {
    let (sender, _receiver) = sync_channel(1);
    let telemetry = AdapterTelemetry::default();

    assert_eq!(
        publish_futures_event(&sender, trade(), &telemetry),
        PublicationAdmission::Accepted
    );
    for _ in 0..2 {
        assert_eq!(
            publish_futures_event(&sender, trade(), &telemetry),
            PublicationAdmission::Full
        );
    }
    assert_eq!(
        publish_futures_event(&sender, mark(), &telemetry),
        PublicationAdmission::Full
    );

    let drops = telemetry.dropped.snapshot();
    assert_eq!(
        drops,
        AdapterDrops {
            trades: 2,
            mark_prices: 1,
            ..AdapterDrops::default()
        }
    );
    assert_eq!(drops.total(), 3);
    assert_eq!(
        drops.total(),
        telemetry.drops.load(std::sync::atomic::Ordering::Relaxed),
        "the per-kind ledger and the total must agree"
    );
}

#[test]
fn an_adapter_that_dropped_nothing_reports_zero_drops() {
    let mut config = AdapterConfig::btcusdt();
    config.endpoint = "ws://127.0.0.1:1/stream".to_owned();
    config.exchange_info_endpoint = "http://127.0.0.1:1/exchangeInfo".to_owned();
    config.reconnect_limit = 0;
    let adapter = BinancePublicAdapter::start(config).unwrap();
    assert_eq!(adapter.drops(), AdapterDrops::default());
}
