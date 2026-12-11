use crate::{
    AggressorSide, AggressorTradeEvent, DepthDelta, DepthSnapshot, InstrumentGrid, MarkPriceEvent,
    MarketEvent, SourceIdentity, SourceVenue, TradeEvent,
};

pub(crate) fn depth(exchange_time_us: u64, final_update_id: u64) -> MarketEvent {
    MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: final_update_id,
        final_update_id,
        previous_final_update_id: None,
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: Vec::new(),
        asks: Vec::new(),
        exchange_time_us,
        received_time_us: exchange_time_us + 7,
    })
}

pub(crate) fn snapshot(exchange_time_us: u64, last_update_id: u64) -> MarketEvent {
    MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id,
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: Vec::new(),
        asks: Vec::new(),
        exchange_time_us,
        received_time_us: exchange_time_us + 7,
    })
}

pub(crate) fn trade(exchange_time_us: u64, trade_id: u64) -> MarketEvent {
    MarketEvent::Trade(TradeEvent {
        symbol: "BTCUSDT".to_owned(),
        trade_id,
        price: 100.0,
        quantity: 1.0,
        exchange_time_us,
        received_time_us: exchange_time_us + 9,
    })
}

#[test]
fn every_event_exposes_its_exchange_and_receive_time_in_microseconds() {
    assert_eq!(depth(1_000, 5).exchange_time_us(), 1_000);
    assert_eq!(depth(1_000, 5).received_time_us(), 1_007);
    assert_eq!(snapshot(2_000, 5).exchange_time_us(), 2_000);
    assert_eq!(trade(3_000, 1).exchange_time_us(), 3_000);
    assert_eq!(trade(3_000, 1).received_time_us(), 3_009);

    let mark = MarketEvent::MarkPrice(MarkPriceEvent {
        symbol: "BTCUSDT".to_owned(),
        mark_price: 100.0,
        exchange_time_us: 4_000,
        received_time_us: 4_500,
    });
    assert_eq!(mark.exchange_time_us(), 4_000);
    assert_eq!(mark.received_time_us(), 4_500);

    let aggressor = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence: 9,
            event_time_us: 5_000,
            receive_time_us: 5_300,
            source_revision: 1,
            source_fingerprint: 2,
        },
        side: AggressorSide::Buy,
        price: 100.0,
        quantity: 1.0,
    });
    assert_eq!(aggressor.exchange_time_us(), 5_000);
    assert_eq!(aggressor.received_time_us(), 5_300);
}
