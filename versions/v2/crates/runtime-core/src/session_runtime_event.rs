use crate::MarketEvent;

pub(crate) fn market_event_identity(event: &MarketEvent, current_revision: u64) -> (u64, u64, u64) {
    match event {
        MarketEvent::DepthSnapshot(value) => (
            value.last_update_id,
            value.received_time_us,
            value.exchange_time_us,
        ),
        MarketEvent::Depth(value) => (
            value.final_update_id,
            value.received_time_us,
            value.exchange_time_us,
        ),
        MarketEvent::Trade(value) => (
            value.trade_id,
            value.received_time_us,
            value.exchange_time_us,
        ),
        MarketEvent::MarkPrice(value) => (
            current_revision,
            value.received_time_us,
            value.exchange_time_us,
        ),
        MarketEvent::AggressorTrade(value) => source_identity(&value.source),
        MarketEvent::ReferencePrice(value) => source_identity(&value.source),
        MarketEvent::OpenInterest(value) => source_identity(&value.source),
        MarketEvent::Liquidation(value) => source_identity(&value.source),
        MarketEvent::SpotTrade(value) => source_identity(&value.source),
        MarketEvent::SpotBook(value) => source_identity(&value.source),
    }
}

fn source_identity(value: &crate::SourceIdentity) -> (u64, u64, u64) {
    (value.sequence, value.receive_time_us, value.event_time_us)
}
