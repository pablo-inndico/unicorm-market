use v2_runtime_core::UnixMicros;

mod support;

use support::{
    assess_prices, cross_source_compatible, has_future_input, is_source, metric_identity,
    trade_limitations, unavailable,
};

use super::{IndexPriceFact, MarkPriceFact, PerpetualTradePriceFact, SpotTradePriceFact};
use crate::{
    DataClass, FormulaId, IdentityError, LimitationCode, LimitationSet, MarketFamily, MetricId,
    MetricIdentity, MetricSnapshot, ObservationAvailability, ProviderSampleIdentity, SourceRoute,
};

type DivergenceInputs = (
    Option<ProviderSampleIdentity>,
    Option<ProviderSampleIdentity>,
);

/// Freshness and cross-source clock policy applied to one divergence assessment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DivergencePolicy {
    pub stale_after_us: u64,
    pub max_cross_source_skew_us: u64,
}

impl DivergencePolicy {
    pub const fn new(
        stale_after_us: u64,
        max_cross_source_skew_us: u64,
    ) -> Result<Self, IdentityError> {
        if stale_after_us == 0 {
            return Err(IdentityError::ZeroWindow);
        }
        Ok(Self {
            stale_after_us,
            max_cross_source_skew_us,
        })
    }
}

/// One immutable V2-derived divergence plus the exact facts used to assess it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriceDivergenceAssessment {
    pub metric: MetricSnapshot,
    pub reference_input: Option<ProviderSampleIdentity>,
    pub comparison_input: Option<ProviderSampleIdentity>,
}

impl PriceDivergenceAssessment {
    #[must_use]
    pub const fn data_class(&self) -> DataClass {
        DataClass::V2DerivedMetric
    }
}

/// Pure point-in-time reducer for accepted Spot and USD-M perpetual trades.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpotPerpetualBasisReducer {
    policy: DivergencePolicy,
}

impl SpotPerpetualBasisReducer {
    #[must_use]
    pub const fn new(policy: DivergencePolicy) -> Self {
        Self { policy }
    }

    #[must_use]
    pub fn assess(
        self,
        spot: Option<&SpotTradePriceFact>,
        perpetual: Option<&PerpetualTradePriceFact>,
        assessed_at_us: UnixMicros,
    ) -> PriceDivergenceAssessment {
        let inputs = (
            spot.map(|value| value.identity),
            perpetual.map(|value| value.identity),
        );
        let limitations = trade_limitations(spot, perpetual);
        let reject = |limitation| {
            unavailable(
                self.identity(),
                assessed_at_us,
                inputs,
                limitations,
                limitation,
                ObservationAvailability::Unavailable,
            )
        };
        let (Some(spot), Some(perpetual)) = (spot, perpetual) else {
            return reject(LimitationCode::PayloadIdentityMissing);
        };
        if !is_source(
            spot.identity.source,
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
        ) || !is_source(
            perpetual.identity.source,
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
        ) {
            return reject(LimitationCode::UnsupportedRoute);
        }
        if !cross_source_compatible(spot.identity.source, perpetual.identity.source) {
            return reject(LimitationCode::InvalidProviderValue);
        }
        if has_future_input(inputs, assessed_at_us, self.policy.max_cross_source_skew_us) {
            return reject(LimitationCode::InvalidProviderValue);
        }
        if spot
            .identity
            .event_time_us
            .abs_diff(perpetual.identity.event_time_us)
            > self.policy.max_cross_source_skew_us
        {
            return reject(LimitationCode::ExcessiveJoinSkew);
        }
        assess_prices(
            self.identity(),
            self.policy,
            spot.price,
            perpetual.price,
            assessed_at_us,
            inputs,
            limitations,
        )
    }

    fn identity(self) -> MetricIdentity {
        metric_identity(
            MetricId::SpotPerpetualBasis,
            FormulaId::SpotPerpetualBasisV1,
            self.policy.stale_after_us,
        )
    }
}

/// Pure point-in-time reducer for one Binance mark/index envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarkIndexPremiumReducer {
    policy: DivergencePolicy,
}

impl MarkIndexPremiumReducer {
    #[must_use]
    pub const fn new(policy: DivergencePolicy) -> Self {
        Self { policy }
    }

    #[must_use]
    pub fn assess(
        self,
        mark: Option<&MarkPriceFact>,
        index: Option<&IndexPriceFact>,
        assessed_at_us: UnixMicros,
    ) -> PriceDivergenceAssessment {
        let inputs = (
            index.map(|value| value.identity),
            mark.map(|value| value.identity),
        );
        let reject = |limitation| {
            unavailable(
                self.identity(),
                assessed_at_us,
                inputs,
                LimitationSet::default(),
                limitation,
                ObservationAvailability::Unavailable,
            )
        };
        let (Some(mark), Some(index)) = (mark, index) else {
            return reject(LimitationCode::PayloadIdentityMissing);
        };
        if !is_source(
            mark.identity.source,
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
        ) || !is_source(
            index.identity.source,
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
        ) {
            return reject(LimitationCode::UnsupportedRoute);
        }
        if mark.identity != index.identity {
            return reject(LimitationCode::InvalidProviderValue);
        }
        assess_prices(
            self.identity(),
            self.policy,
            index.price,
            mark.price,
            assessed_at_us,
            inputs,
            LimitationSet::default(),
        )
    }

    fn identity(self) -> MetricIdentity {
        metric_identity(
            MetricId::MarkIndexPremium,
            FormulaId::MarkIndexPremiumV1,
            self.policy.stale_after_us,
        )
    }
}
