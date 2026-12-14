//! One clock for every market event: the exchange event time.
use crate::{MarketEvent, UnixMicros, session_runtime_event::market_event_identity};

impl MarketEvent {
    /// Identity published by typed source adapters. Native depth carries sequence and generation instead.
    #[must_use]
    pub fn source_identity(&self) -> Option<&crate::SourceIdentity> {
        match self {
            Self::AggressorTrade(v) => Some(&v.source),
            Self::ReferencePrice(v) => Some(&v.source),
            Self::OpenInterest(v) => Some(&v.source),
            Self::Liquidation(v) => Some(&v.source),
            Self::SpotBook(v) => Some(&v.source),
            Self::SpotTrade(v) => Some(&v.source),
            Self::DepthSnapshot(_) | Self::Depth(_) | Self::Trade(_) | Self::MarkPrice(_) => None,
        }
    }
    /// Instrument carried by the provider event, before it touches scoped consumers.
    #[must_use]
    pub fn instrument(&self) -> &str {
        match self {
            Self::DepthSnapshot(v) => &v.symbol,
            Self::Depth(v) => &v.symbol,
            Self::Trade(v) => &v.symbol,
            Self::MarkPrice(v) => &v.symbol,
            Self::AggressorTrade(v) => &v.source.instrument,
            Self::ReferencePrice(v) => &v.source.instrument,
            Self::OpenInterest(v) => &v.source.instrument,
            Self::Liquidation(v) => &v.source.instrument,
            Self::SpotBook(v) => &v.source.instrument,
            Self::SpotTrade(v) => &v.source.instrument,
        }
    }

    /// When the exchange says the event happened.
    #[must_use]
    pub fn exchange_time_us(&self) -> UnixMicros {
        market_event_identity(self, 0).2
    }

    /// When this process received the event, on the local clock.
    #[must_use]
    pub fn received_time_us(&self) -> UnixMicros {
        market_event_identity(self, 0).1
    }
}

#[cfg(test)]
#[path = "event_time_spec.rs"]
pub(crate) mod spec;
