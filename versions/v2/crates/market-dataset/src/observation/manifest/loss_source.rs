//! Fixed copied source evidence, not a producer capability or restored authority.
use v2_market_observation::{
    DataClass, MarketFamily as M, ObservationFamily as F, ObservationPayload, SourceIdentity,
    SourceRoute as R, TypedObservation,
};
#[path = "loss_source/codec.rs"]
mod codec;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordedInputKind {
    Ordinary,
    RichTrade,
    Quality,
    RouteOnly,
}

/// Fixed-size origin of one loss. No source String allocation on capture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationLossSource {
    pub source: SourceIdentity,
    pub kind: RecordedInputKind,
}

impl ObservationLossSource {
    #[must_use]
    pub fn from_observation(value: TypedObservation) -> Option<Self> {
        let h = value.header;
        if h.family != value.payload.family() || h.data_class != value.payload.data_class() {
            return None;
        }
        let kind = if matches!(value.payload, ObservationPayload::ExecutedTradeRpi { .. }) {
            RecordedInputKind::RichTrade
        } else if h.data_class == DataClass::QualityMetadata {
            RecordedInputKind::Quality
        } else {
            RecordedInputKind::Ordinary
        };
        let result = Self {
            source: h.sample.source,
            kind,
        };
        result.valid_for(h.family).then_some(result)
    }
    #[must_use]
    pub fn route_only(source: SourceIdentity) -> Option<Self> {
        let value = Self {
            source,
            kind: RecordedInputKind::RouteOnly,
        };
        value.valid_for(F::ExecutedTrade).then_some(value)
    }
    pub(crate) fn valid_for(self, family: F) -> bool {
        let source = self.source;
        if source.settings_revision == 0
            || (source.source_generation == 0 && self.kind != RecordedInputKind::Quality)
        {
            return false;
        }
        if self.kind == RecordedInputKind::RichTrade {
            return family == F::ExecutedTrade
                && matches!(source.market_family, M::UsdM | M::CoinM)
                && source.route == R::FuturesPublicTrade
                && source.provenance
                    != v2_market_observation::IdentityProvenance::CompatibilityRoute;
        }
        if self.kind == RecordedInputKind::RouteOnly {
            return family == F::ExecutedTrade
                && matches!(source.market_family, M::UsdM | M::CoinM)
                && source.route == R::FuturesPublicTrade;
        }
        if self.kind == RecordedInputKind::Quality
            && !matches!(
                family,
                F::CurrentOpenInterest
                    | F::HistoricalOpenInterest
                    | F::FundingPolicy
                    | F::ProviderBasis
                    | F::ForcedLiquidation
                    | F::GlobalAccountRatio
                    | F::TopTraderAccountRatio
                    | F::TopTraderPositionRatio
            )
        {
            return false;
        }
        if self.kind == RecordedInputKind::Quality
            && matches!(family, F::CurrentOpenInterest | F::HistoricalOpenInterest)
        {
            let provenance = if family == F::CurrentOpenInterest {
                v2_market_observation::IdentityProvenance::CompatibilityRoute
            } else {
                v2_market_observation::IdentityProvenance::PayloadVerified
            };
            if source.market_family != M::UsdM
                || source.source_generation == 0
                || source.provenance != provenance
            {
                return false;
            }
        }
        match family {
            F::ExecutedTrade => matches!(
                (source.market_family, source.route),
                (M::Spot, R::SpotPublicTrade) | (M::UsdM | M::CoinM, R::FuturesPublicTrade)
            ),
            F::ReferencePrice => source.route == R::MarkPrice,
            F::CurrentOpenInterest => source.route == R::CurrentOpenInterest,
            F::HistoricalOpenInterest => source.route == R::HistoricalOpenInterest,
            F::FundingPolicy => source.route == R::FundingPolicy,
            F::ProviderBasis => source.route == R::ProviderBasis,
            F::ForcedLiquidation => source.route == R::ForcedLiquidation,
            F::GlobalAccountRatio => source.route == R::GlobalAccountRatio,
            F::TopTraderAccountRatio => source.route == R::TopTraderAccountRatio,
            F::TopTraderPositionRatio => source.route == R::TopTraderPositionRatio,
            F::RpiDepth => source.route == R::RpiDepth,
            F::DerivedMetric => false,
        }
    }
}

#[cfg(test)]
#[path = "loss_source/spec.rs"]
mod spec;
