//! Classification is separate from the physical counter retirement domain.
use v2_market_observation::{
    DataClass, IdentityProvenance as P, MarketFamily as M, ObservationFamily, ObservationPayload,
    SourceRoute as R,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TradeNamespace(usize);

impl TradeNamespace {
    pub(crate) fn classify(value: v2_market_observation::TypedObservation) -> Option<Self> {
        let h = value.header;
        if h.family != ObservationFamily::ExecutedTrade
            || h.data_class != DataClass::DirectMarketEvent
        {
            return None;
        }
        let source = h.sample.source;
        let rich = matches!(value.payload, ObservationPayload::ExecutedTradeRpi { .. });
        if !rich && !matches!(value.payload, ObservationPayload::ExecutedTrade { .. }) {
            return None;
        }
        let compatibility = source.provenance == P::CompatibilityRoute;
        let slot = match (source.market_family, source.route, rich, compatibility) {
            (M::Spot, R::SpotPublicTrade, false, true) => 0,
            (M::Spot, R::SpotPublicTrade, false, false) => 1,
            (M::UsdM, R::FuturesPublicTrade, false, true) => 2,
            (M::UsdM, R::FuturesPublicTrade, false, false) => 3,
            (M::UsdM, R::FuturesPublicTrade, true, false) => 4,
            (M::CoinM, R::FuturesPublicTrade, false, true) => 5,
            (M::CoinM, R::FuturesPublicTrade, false, false) => 6,
            (M::CoinM, R::FuturesPublicTrade, true, false) => 7,
            _ => return None,
        };
        Some(Self(slot))
    }
    /// Price facts select physical counters without manufacturing trade payloads.
    pub(crate) fn price_source(source: v2_market_observation::SourceIdentity) -> Option<Self> {
        let compatibility = source.provenance == P::CompatibilityRoute;
        match (source.market_family, source.route, compatibility) {
            (M::Spot, R::SpotPublicTrade, true) => Some(Self(0)),
            (M::Spot, R::SpotPublicTrade, false) => Some(Self(1)),
            (M::UsdM, R::FuturesPublicTrade, true) => Some(Self(2)),
            (M::UsdM, R::FuturesPublicTrade, false) => Some(Self(3)),
            _ => None,
        }
    }
    pub(crate) const fn slot(self) -> usize {
        self.0
    }
    pub(crate) const fn counter(self) -> usize {
        match self.0 {
            3 => 4,
            6 => 7,
            slot => slot,
        }
    }
    pub(crate) const fn is_usdm_rich(self) -> bool {
        self.0 == 4
    }
}
