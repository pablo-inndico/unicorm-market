use v2_runtime_core::MarketEvent;

use crate::{FuturesStreamRoute, Subscription};

/// `markPrice@1s` ticks every second, so a market route carrying it that is
/// silent this long is half-open (ten missed frames), never merely quiet.
pub(crate) const MARK_PRICE_IDLE_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

impl Subscription {
    #[must_use]
    pub fn route(self) -> FuturesStreamRoute {
        match self {
            Self::Depth => FuturesStreamRoute::Public,
            Self::Trades | Self::MarkPrice | Self::Funding | Self::Liquidations => {
                FuturesStreamRoute::Market
            }
        }
    }

    pub(crate) fn stream_name(self, symbol: &str) -> String {
        let symbol = symbol.to_ascii_lowercase();
        match self {
            Self::Trades => format!("{symbol}@aggTrade"),
            Self::Depth => format!("{symbol}@depth@100ms"),
            Self::MarkPrice | Self::Funding => format!("{symbol}@markPrice@1s"),
            Self::Liquidations => format!("{symbol}@forceOrder"),
        }
    }
}

pub(crate) fn unique_stream_names(subscriptions: &[Subscription], symbol: &str) -> Vec<String> {
    subscriptions.iter().fold(Vec::new(), |mut streams, value| {
        let stream = value.stream_name(symbol);
        if !streams.contains(&stream) {
            streams.push(stream);
        }
        streams
    })
}

pub(crate) fn event_matches_symbol(event: &MarketEvent, configured: &str) -> bool {
    let actual = match event {
        MarketEvent::Trade(value) => &value.symbol,
        MarketEvent::DepthSnapshot(value) => &value.symbol,
        MarketEvent::Depth(value) => &value.symbol,
        MarketEvent::MarkPrice(value) => &value.symbol,
        MarketEvent::AggressorTrade(value) => &value.source.instrument,
        MarketEvent::ReferencePrice(value) => &value.source.instrument,
        MarketEvent::OpenInterest(value) => &value.source.instrument,
        MarketEvent::Liquidation(value) => &value.source.instrument,
        MarketEvent::SpotTrade(value) => &value.source.instrument,
        MarketEvent::SpotBook(value) => &value.source.instrument,
    };
    actual.eq_ignore_ascii_case(configured)
}
