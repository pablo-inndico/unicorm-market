use v2_runtime_core::{PriceQuotePerBase, UnixMicros};

use super::{
    ProviderBasisCandidate, ProviderBasisPeriodError, ProviderBasisPolicy, ProviderBasisRecordKind,
    ProviderBasisSample, ReferenceAdmission,
};
use crate::{
    LimitationCode, LimitationSet, MarketFamily, ProviderSampleIdentity, SourceRoute, VenueId,
};

pub(super) fn validate_owner_admission(
    prior: Option<ReferenceAdmission>,
    admission: ReferenceAdmission,
) -> Result<(), ProviderBasisPeriodError> {
    if prior.is_some_and(|prior| {
        admission.admission_time_us < prior.admission_time_us
            || admission.admission_ordinal <= prior.admission_ordinal
    }) {
        Err(ProviderBasisPeriodError::NonCausal)
    } else {
        Ok(())
    }
}

pub(super) fn validate_candidate(
    candidate: ProviderBasisCandidate,
    admission: ReferenceAdmission,
) -> Result<(), ProviderBasisPeriodError> {
    let source = candidate.identity.source;
    if source.venue != VenueId::Binance
        || source.market_family != MarketFamily::UsdM
        || source.route != SourceRoute::ProviderBasis
        || candidate.identity.event_time_us != candidate.period_start_us
    {
        return Err(ProviderBasisPeriodError::InvalidIdentity);
    }
    if admission.admission_time_us < candidate.identity.receive_time_us {
        return Err(ProviderBasisPeriodError::NonCausal);
    }
    let values = [
        candidate.index_price,
        candidate.futures_price,
        candidate.absolute_basis,
        candidate.basis_rate,
    ];
    if candidate.index_price <= 0.0
        || candidate.futures_price <= 0.0
        || values.into_iter().any(|value| !value.is_finite())
        || candidate
            .annualized_basis_rate
            .is_some_and(|value| !value.is_finite())
    {
        return Err(ProviderBasisPeriodError::InvalidValue);
    }
    Ok(())
}

pub(super) fn period_end(
    candidate: ProviderBasisCandidate,
) -> Result<u64, ProviderBasisPeriodError> {
    candidate
        .period_start_us
        .checked_add(candidate.period.duration_us())
        .ok_or(ProviderBasisPeriodError::ArithmeticOverflow)
}

pub(super) fn closure_time(
    period_end_us: UnixMicros,
    policy: ProviderBasisPolicy,
) -> Result<u64, ProviderBasisPeriodError> {
    period_end_us
        .checked_add(policy.max_cross_source_skew_us)
        .ok_or(ProviderBasisPeriodError::ArithmeticOverflow)
}

pub(super) fn validate_price_fact(
    identity: ProviderSampleIdentity,
    price: PriceQuotePerBase,
    admission: ReferenceAdmission,
    family: MarketFamily,
    route: SourceRoute,
) -> Result<(), ProviderBasisPeriodError> {
    let source = identity.source;
    if source.venue != VenueId::Binance
        || source.market_family != family
        || source.route != route
        || admission.admission_time_us < identity.receive_time_us
        || !price.is_finite()
        || price <= 0.0
    {
        Err(ProviderBasisPeriodError::InvalidIdentity)
    } else {
        Ok(())
    }
}

pub(super) fn validate_causal_successor(
    prior: ProviderBasisSample,
    candidate: ProviderBasisCandidate,
    admission: ReferenceAdmission,
) -> Result<(), ProviderBasisPeriodError> {
    let prior_source = prior.identity.source;
    let source = candidate.identity.source;
    let sequence_advances = source.source_generation > prior_source.source_generation
        || (source.source_generation == prior_source.source_generation
            && candidate.identity.provider_sequence > prior.identity.provider_sequence);
    if source.settings_revision != prior_source.settings_revision
        || source.settings_fingerprint != prior_source.settings_fingerprint
        || source.pair != prior_source.pair
        || !sequence_advances
        || candidate.identity.receive_time_us < prior.identity.receive_time_us
        || admission.admission_time_us < prior.admission.admission_time_us
        || admission.admission_ordinal <= prior.admission.admission_ordinal
    {
        Err(ProviderBasisPeriodError::NonCausal)
    } else {
        Ok(())
    }
}

pub(super) fn accepted_sample(
    candidate: ProviderBasisCandidate,
    admission: ReferenceAdmission,
    revision: Option<u64>,
    equal: bool,
    closed: bool,
) -> ProviderBasisSample {
    let mut limitations = LimitationSet::default();
    if !closed {
        limitations.insert(LimitationCode::ProvisionalProviderPeriod);
    }
    ProviderBasisSample {
        identity: candidate.identity,
        contract_type: candidate.contract_type,
        period: candidate.period,
        period_start_us: candidate.period_start_us,
        index_price: candidate.index_price,
        futures_price: candidate.futures_price,
        absolute_basis: candidate.absolute_basis,
        basis_rate: candidate.basis_rate,
        annualized_basis_rate: candidate.annualized_basis_rate,
        admission,
        provider_period_revision: revision,
        record_kind: if equal {
            ProviderBasisRecordKind::SameValueConfirmation
        } else {
            ProviderBasisRecordKind::ValueRevision
        },
        is_new_value: !equal,
        closed_at_confirmation: closed,
        limitations,
    }
}

pub(super) fn outside_retention_sample(
    candidate: ProviderBasisCandidate,
    admission: ReferenceAdmission,
    closed: bool,
) -> ProviderBasisSample {
    let mut sample = accepted_sample(candidate, admission, None, true, closed);
    sample.record_kind = ProviderBasisRecordKind::OutsideRetentionAudit;
    sample.is_new_value = false;
    sample
        .limitations
        .insert(LimitationCode::ProviderPeriodOutsideRetention);
    sample
}

pub(super) fn same_period_identity(
    prior: ProviderBasisSample,
    candidate: ProviderBasisCandidate,
) -> bool {
    prior.identity.source.pair == candidate.identity.source.pair
        && prior.contract_type == candidate.contract_type
        && prior.period == candidate.period
        && prior.period_start_us == candidate.period_start_us
}

pub(super) fn same_tuple(prior: ProviderBasisSample, candidate: ProviderBasisCandidate) -> bool {
    same_period_identity(prior, candidate)
        && prior.index_price.to_bits() == candidate.index_price.to_bits()
        && prior.futures_price.to_bits() == candidate.futures_price.to_bits()
        && prior.absolute_basis.to_bits() == candidate.absolute_basis.to_bits()
        && prior.basis_rate.to_bits() == candidate.basis_rate.to_bits()
        && prior.annualized_basis_rate.map(f64::to_bits)
            == candidate.annualized_basis_rate.map(f64::to_bits)
}
