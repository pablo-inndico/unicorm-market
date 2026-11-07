use v2_runtime_core::{PriceQuotePerBase, UnixMicros, relative_change_bps};

use super::{DivergenceInputs, DivergencePolicy, PriceDivergenceAssessment};
use crate::{
    CanonicalUnit, FormulaId, LimitationCode, LimitationSet, MarketFamily, MetricId,
    MetricIdentity, MetricSnapshot, ObservationAvailability, PerpetualTradePriceFact,
    SourceIdentity, SourceRoute, SpotTradePriceFact, VenueId,
};

pub(super) fn assess_prices(
    identity: MetricIdentity,
    policy: DivergencePolicy,
    reference: PriceQuotePerBase,
    comparison: PriceQuotePerBase,
    assessed_at_us: UnixMicros,
    inputs: DivergenceInputs,
    limitations: LimitationSet,
) -> PriceDivergenceAssessment {
    let reject = |limitation| {
        unavailable(
            identity,
            assessed_at_us,
            inputs,
            limitations,
            limitation,
            ObservationAvailability::Unavailable,
        )
    };
    if reference == 0.0 {
        return reject(LimitationCode::ZeroDenominator);
    }
    if !reference.is_finite() || reference < 0.0 || !comparison.is_finite() || comparison <= 0.0 {
        return reject(LimitationCode::InvalidProviderValue);
    }
    if has_future_input(inputs, assessed_at_us, policy.max_cross_source_skew_us) {
        return reject(LimitationCode::InvalidProviderValue);
    }
    if [inputs.0, inputs.1]
        .into_iter()
        .flatten()
        .any(|input| assessed_at_us.saturating_sub(input.event_time_us) > policy.stale_after_us)
    {
        return unavailable(
            identity,
            assessed_at_us,
            inputs,
            limitations,
            LimitationCode::StaleInput,
            ObservationAvailability::Stale,
        );
    }
    let Ok(value) = relative_change_bps(comparison, reference) else {
        return reject(LimitationCode::ArithmeticOverflow);
    };
    PriceDivergenceAssessment {
        metric: MetricSnapshot {
            identity,
            value: Some(value),
            observed_at_us: assessed_at_us,
            availability: ObservationAvailability::Authoritative,
            limitations,
        },
        reference_input: inputs.0,
        comparison_input: inputs.1,
    }
}

pub(super) fn has_future_input(
    inputs: DivergenceInputs,
    assessed_at_us: UnixMicros,
    tolerance_us: u64,
) -> bool {
    let ceiling = assessed_at_us.saturating_add(tolerance_us);
    [inputs.0, inputs.1]
        .into_iter()
        .flatten()
        .any(|input| input.event_time_us > ceiling || input.receive_time_us > ceiling)
}

pub(super) fn unavailable(
    identity: MetricIdentity,
    assessed_at_us: UnixMicros,
    inputs: DivergenceInputs,
    mut limitations: LimitationSet,
    limitation: LimitationCode,
    availability: ObservationAvailability,
) -> PriceDivergenceAssessment {
    limitations.insert(limitation);
    PriceDivergenceAssessment {
        metric: MetricSnapshot {
            identity,
            value: None,
            observed_at_us: assessed_at_us,
            availability,
            limitations,
        },
        reference_input: inputs.0,
        comparison_input: inputs.1,
    }
}

pub(super) fn metric_identity(
    metric: MetricId,
    formula: FormulaId,
    stale_after_us: u64,
) -> MetricIdentity {
    MetricIdentity::new(metric, formula, CanonicalUnit::BasisPoints, stale_after_us)
        .expect("divergence policy requires a positive freshness window")
}

pub(super) fn is_source(source: SourceIdentity, family: MarketFamily, route: SourceRoute) -> bool {
    source.venue == VenueId::Binance && source.market_family == family && source.route == route
}

pub(super) fn cross_source_compatible(left: SourceIdentity, right: SourceIdentity) -> bool {
    left.venue == right.venue
        && left.pair == right.pair
        && left.settings_revision == right.settings_revision
        && left.settings_fingerprint == right.settings_fingerprint
}

pub(super) fn trade_limitations(
    spot: Option<&SpotTradePriceFact>,
    perpetual: Option<&PerpetualTradePriceFact>,
) -> LimitationSet {
    spot.into_iter()
        .flat_map(|value| value.limitations.iter())
        .chain(
            perpetual
                .into_iter()
                .flat_map(|value| value.limitations.iter()),
        )
        .fold(LimitationSet::default(), |mut result, limitation| {
            result.insert(limitation);
            result
        })
}
