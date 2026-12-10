//! One coherent normalized test event for the same captured rich trade.
use v2_market_data_binance::AggregateTradeCompanion;
use v2_runtime_core::{AggressorSide, MarketEvent, SharedSettingsSnapshot};

pub(super) fn canonical_trade_matching(
    settings: &SharedSettingsSnapshot,
    companion: &AggregateTradeCompanion,
) -> MarketEvent {
    assert_eq!(companion.source_revision, settings.revision());
    assert_eq!(companion.source_fingerprint, settings.fingerprint());
    assert_eq!(companion.pair.as_str(), settings.pair().as_str());
    let mut primary = super::accepted_trade_at(settings, companion.aggregate_id);
    let MarketEvent::AggressorTrade(event) = &mut primary else {
        panic!("expected the accepted trade fixture");
    };
    event.price = companion.price;
    event.quantity = companion.total_quantity;
    event.side = if companion.buyer_is_maker {
        AggressorSide::Sell
    } else {
        AggressorSide::Buy
    };
    event.source.event_time_us = companion.event_time_us;
    event.source.receive_time_us = companion.receive_time_us;
    primary
}
