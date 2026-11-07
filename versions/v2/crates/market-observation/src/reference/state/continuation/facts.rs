use super::ReferenceContinuationError as Error;
use crate::{
    AdmittedReferenceFact, LimitationSet, MarketFamily, PerpetualTradePriceFact,
    ProviderSampleIdentity, ReferenceAdmission, ReferenceFact, ReferenceSourceQuality, SourceRoute,
    SpotTradePriceFact,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(in crate::reference) fn known(value: LimitationSet) -> bool {
    value.iter().count() == value.len()
}

pub(in crate::reference) fn admission(value: ReferenceAdmission, cut: u64) -> bool {
    value.admission_ordinal > 0 && value.admission_time_us <= cut
}
pub(in crate::reference) fn precedes(
    value: ReferenceAdmission,
    last: Option<ReferenceAdmission>,
) -> bool {
    last.is_some_and(|last| {
        value.admission_ordinal <= last.admission_ordinal
            && if value.admission_ordinal == last.admission_ordinal {
                value.admission_time_us == last.admission_time_us
            } else {
                value.admission_time_us <= last.admission_time_us
            }
    })
}

pub(in crate::reference) fn identity(
    value: ProviderSampleIdentity,
    at: ReferenceAdmission,
    settings: &SharedSettingsSnapshot,
    cut: u64,
    market: MarketFamily,
    route: SourceRoute,
) -> bool {
    let source = value.source;
    admission(at, cut)
        && source.pair.as_str() == settings.pair().as_str()
        && source.settings_revision == settings.revision()
        && source.settings_fingerprint == settings.fingerprint()
        && source.source_generation > 0
        && source.market_family == market
        && source.route == route
        && value.event_time_us <= value.receive_time_us
        && value.receive_time_us <= at.admission_time_us
}

pub(in crate::reference) fn fact(
    value: ReferenceFact,
    at: ReferenceAdmission,
    settings: &SharedSettingsSnapshot,
    cut: u64,
    path: &'static str,
    index: Option<usize>,
) -> Result<(), Error> {
    let positive = |v: f64| v.is_finite() && v > 0.0;
    let quantity = |v: f64| v.is_finite() && v >= 0.0;
    let (market, route, numeric) = match value {
        ReferenceFact::SpotTrade(v) => (
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
            positive(v.price) && quantity(v.quantity) && known(v.limitations),
        ),
        ReferenceFact::PerpetualTrade(v) => (
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            positive(v.price) && quantity(v.quantity) && known(v.limitations),
        ),
        ReferenceFact::Mark(v) => (
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
            positive(v.price),
        ),
        ReferenceFact::Index(v) => (
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
            positive(v.price),
        ),
        ReferenceFact::EstimatedSettlement(v) => (
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
            positive(v.price),
        ),
        ReferenceFact::CurrentFunding(v) => (
            MarketFamily::UsdM,
            SourceRoute::MarkPrice,
            v.funding_rate.is_none_or(f64::is_finite),
        ), // next funding is a FUTURE schedule, not an observed input.
        ReferenceFact::FundingPolicy(v) => (
            MarketFamily::UsdM,
            SourceRoute::FundingPolicy,
            v.adjusted_rate_cap.is_finite()
                && v.adjusted_rate_floor.is_finite()
                && v.adjusted_rate_cap >= v.adjusted_rate_floor
                && v.funding_interval_hours > 0,
        ),
        ReferenceFact::ProviderBasis(v) => (
            MarketFamily::UsdM,
            SourceRoute::ProviderBasis,
            positive(v.index_price)
                && positive(v.futures_price)
                && v.absolute_basis.is_finite()
                && v.basis_rate.is_finite()
                && v.annualized_basis_rate.is_none_or(f64::is_finite),
        ),
    };
    Error::ensure(
        numeric && identity(value.identity(), at, settings, cut, market, route),
        path,
        index,
    )
}

pub(in crate::reference) fn same_spot(
    a: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    b: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
) -> bool {
    a == b
        && a.map(|v| (v.fact.price.to_bits(), v.fact.quantity.to_bits()))
            == b.map(|v| (v.fact.price.to_bits(), v.fact.quantity.to_bits()))
}
pub(in crate::reference) fn same_perpetual(
    a: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    b: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
) -> bool {
    a == b
        && a.map(|v| (v.fact.price.to_bits(), v.fact.quantity.to_bits()))
            == b.map(|v| (v.fact.price.to_bits(), v.fact.quantity.to_bits()))
}

#[derive(Clone, Copy)]
pub(super) enum Held {
    Fact(ReferenceFact),
    Quality(ReferenceSourceQuality),
}

impl Held {
    pub(super) fn compatible(self, other: Self) -> bool {
        match (self, other) {
            (Self::Quality(a), Self::Quality(b)) => a == b,
            (Self::Fact(a), Self::Fact(b)) => {
                if std::mem::discriminant(&a) == std::mem::discriminant(&b) {
                    a == b && scalar_bits(a) == scalar_bits(b)
                } else {
                    reference_bundle(a) && reference_bundle(b) && a.identity() == b.identity()
                }
            }
            _ => false,
        }
    }
}

fn reference_bundle(v: ReferenceFact) -> bool {
    matches!(
        v,
        ReferenceFact::Mark(_)
            | ReferenceFact::Index(_)
            | ReferenceFact::EstimatedSettlement(_)
            | ReferenceFact::CurrentFunding(_)
    )
}

fn scalar_bits(v: ReferenceFact) -> [Option<u64>; 5] {
    let values = match v {
        ReferenceFact::SpotTrade(v) => [Some(v.price), Some(v.quantity), None, None, None],
        ReferenceFact::PerpetualTrade(v) => [Some(v.price), Some(v.quantity), None, None, None],
        ReferenceFact::Mark(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::Index(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::EstimatedSettlement(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::CurrentFunding(v) => [v.funding_rate, None, None, None, None],
        ReferenceFact::FundingPolicy(v) => [
            Some(v.adjusted_rate_cap),
            Some(v.adjusted_rate_floor),
            None,
            None,
            None,
        ],
        ReferenceFact::ProviderBasis(v) => [
            Some(v.index_price),
            Some(v.futures_price),
            Some(v.absolute_basis),
            Some(v.basis_rate),
            v.annualized_basis_rate,
        ],
    };
    values.map(|v| v.map(f64::to_bits))
}
