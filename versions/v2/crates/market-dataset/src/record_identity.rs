use v2_runtime_core::{MarketEvent, SourceIdentity, SourceVenue};

pub(crate) struct EventIdentity {
    pub(crate) sequence_first: u64,
    pub(crate) sequence: u64,
    pub(crate) previous_sequence: Option<u64>,
    pub(crate) source_generation: u64,
    pub(crate) event_family: String,
    pub(crate) instrument: String,
    pub(crate) source: String,
    pub(crate) event_time_us: u64,
    pub(crate) receive_time_us: u64,
    pub(crate) revision: u64,
    pub(crate) fingerprint: u64,
}

pub(crate) fn event_identity(event: &MarketEvent) -> EventIdentity {
    match event {
        MarketEvent::DepthSnapshot(value) => EventIdentity {
            sequence_first: value.last_update_id,
            sequence: value.last_update_id,
            previous_sequence: None,
            source_generation: value.source_generation,
            event_family: "depth".to_owned(),
            instrument: value.symbol.clone(),
            source: "binance-futures-depth".to_owned(),
            event_time_us: value.exchange_time_us,
            receive_time_us: value.received_time_us,
            revision: 0,
            fingerprint: 0,
        },
        MarketEvent::Depth(value) => EventIdentity {
            sequence_first: value.first_update_id,
            sequence: value.final_update_id,
            previous_sequence: value.previous_final_update_id,
            source_generation: value.source_generation,
            event_family: "depth".to_owned(),
            instrument: value.symbol.clone(),
            source: "binance-futures-depth".to_owned(),
            event_time_us: value.exchange_time_us,
            receive_time_us: value.received_time_us,
            revision: 0,
            fingerprint: 0,
        },
        MarketEvent::Trade(value) => simple_identity(
            value.trade_id,
            "trade",
            &value.symbol,
            "binance-futures-trade",
            value.exchange_time_us,
            value.received_time_us,
        ),
        MarketEvent::MarkPrice(value) => simple_identity(
            value.exchange_time_us,
            "mark_price",
            &value.symbol,
            "binance-futures-mark",
            value.exchange_time_us,
            value.received_time_us,
        ),
        MarketEvent::AggressorTrade(value) => from_source("aggressor_trade", &value.source),
        MarketEvent::ReferencePrice(value) => from_source("reference_price", &value.source),
        MarketEvent::OpenInterest(value) => from_source("open_interest", &value.source),
        MarketEvent::Liquidation(value) => from_source("liquidation", &value.source),
        MarketEvent::SpotTrade(value) => from_source("spot_trade", &value.source),
        MarketEvent::SpotBook(value) => from_source("spot_book", &value.source),
    }
}

fn simple_identity(
    sequence: u64,
    family: &str,
    instrument: &str,
    source: &str,
    event_time_us: u64,
    receive_time_us: u64,
) -> EventIdentity {
    EventIdentity {
        sequence_first: sequence,
        sequence,
        previous_sequence: None,
        source_generation: 0,
        event_family: family.to_owned(),
        instrument: instrument.to_owned(),
        source: source.to_owned(),
        event_time_us,
        receive_time_us,
        revision: 0,
        fingerprint: 0,
    }
}

fn from_source(family: &str, value: &SourceIdentity) -> EventIdentity {
    let source = match value.venue {
        SourceVenue::FuturesPerpetual => "binance-futures",
        SourceVenue::Spot => "binance-spot",
    };
    let mut result = simple_identity(
        value.sequence,
        family,
        &value.instrument,
        source,
        value.event_time_us,
        value.receive_time_us,
    );
    result.revision = value.source_revision;
    result.fingerprint = value.source_fingerprint;
    result
}
