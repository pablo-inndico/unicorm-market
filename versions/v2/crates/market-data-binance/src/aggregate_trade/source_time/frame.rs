//! Exact immutable association; Settings IDs may be rebased after canonical acceptance.
use crate::{
    AdapterPairIdentity, FuturesMarketFamily, FuturesStreamRoute, MarkPriceCompanion,
    MarkPriceFrame,
};
use v2_runtime_core::{MarketEvent, SourceVenue};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TimeFrame {
    Mark {
        family: FuturesMarketFamily,
        route: FuturesStreamRoute,
        pair: AdapterPairIdentity,
        symbol: AdapterPairIdentity,
        generation: u64,
        frame: MarkPriceFrame,
    },
    Oi {
        pair: AdapterPairIdentity,
        sequence: u64,
        event: u64,
        receive: u64,
        quantity: u64,
        requested: u64,
        observed: Option<u64>,
        rate_limited: bool,
    },
}
impl TimeFrame {
    pub fn mark(value: MarkPriceCompanion) -> Self {
        Self::Mark {
            family: value.market_family,
            route: value.route,
            pair: value.pair,
            symbol: value.symbol,
            generation: value.source_generation,
            frame: value.frame,
        }
    }
    pub fn oi(event: &MarketEvent) -> Option<Self> {
        let MarketEvent::OpenInterest(v) = event else {
            return None;
        };
        if v.source.venue != SourceVenue::FuturesPerpetual {
            return None;
        }
        Some(Self::Oi {
            pair: AdapterPairIdentity::new(&v.source.instrument).ok()?,
            sequence: v.source.sequence,
            event: v.source.event_time_us,
            receive: v.source.receive_time_us,
            quantity: v.open_interest_base.to_bits(),
            requested: v.requested_cadence_us,
            observed: v.observed_cadence_us,
            rate_limited: v.rate_limited,
        })
    }
    pub fn clocks(self) -> (u64, u64) {
        match self {
            Self::Mark { frame, .. } => (frame.event_time_us, frame.receive_time_us),
            Self::Oi { event, receive, .. } => (event, receive),
        }
    }
}
