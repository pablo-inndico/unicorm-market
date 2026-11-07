use super::{ProviderBasisBoundaryCheckpoint, ProviderBasisPeriod, ProviderBasisSample};
use crate::{
    CanonicalUnit, FormulaId, LimitationCode, LimitationSet, MetricId, MetricIdentity,
    MetricSnapshot, ObservationAvailability, ProviderSampleIdentity,
};
use v2_runtime_core::ratio_to_bps;

/// Provider-versus-V2 basis comparison with every exact input identity retained.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisReconciliationAssessment {
    pub metric: MetricSnapshot,
    pub provider_input: Option<ProviderSampleIdentity>,
    pub spot_input: Option<ProviderSampleIdentity>,
    pub perpetual_input: Option<ProviderSampleIdentity>,
}

pub(super) fn reconcile(
    provider: Option<ProviderBasisSample>,
    checkpoint: Option<ProviderBasisBoundaryCheckpoint>,
) -> Option<ProviderBasisReconciliationAssessment> {
    let provider = provider?;
    let observed_at_us = provider
        .period_start_us
        .checked_add(provider.period.duration_us())?;
    let identity = MetricIdentity::new(
        MetricId::ProviderBasisReconciliation,
        FormulaId::ProviderBasisReconciliationV1,
        CanonicalUnit::BasisPoints,
        ProviderBasisPeriod::FiveMinutes.duration_us(),
    )
    .expect("five-minute reconciliation has a positive window");
    let mut limitations = provider.limitations;
    let inputs = checkpoint.map_or((None, None), |value| {
        merge_limitations(&mut limitations, value.basis.metric.limitations);
        (
            value.spot.map(|input| input.fact.identity),
            value.perpetual.map(|input| input.fact.identity),
        )
    });
    let (value, availability) = reconciliation_value(provider, checkpoint, &mut limitations);
    Some(ProviderBasisReconciliationAssessment {
        metric: MetricSnapshot {
            identity,
            value,
            observed_at_us,
            availability,
            limitations,
        },
        provider_input: Some(provider.identity),
        spot_input: inputs.0,
        perpetual_input: inputs.1,
    })
}

fn reconciliation_value(
    provider: ProviderBasisSample,
    checkpoint: Option<ProviderBasisBoundaryCheckpoint>,
    limitations: &mut LimitationSet,
) -> (Option<f64>, ObservationAvailability) {
    if !provider.closed_at_confirmation {
        limitations.insert(LimitationCode::ProvisionalProviderPeriod);
        return (None, ObservationAvailability::Unavailable);
    }
    let Some(checkpoint) = checkpoint else {
        limitations.insert(LimitationCode::NotComparablePeriod);
        return (None, ObservationAvailability::Unavailable);
    };
    let Some(v2_basis_bps) = checkpoint.basis.metric.value else {
        return (None, checkpoint.basis.metric.availability);
    };
    let Ok(provider_basis_bps) = ratio_to_bps(provider.basis_rate) else {
        limitations.insert(LimitationCode::ArithmeticOverflow);
        return (None, ObservationAvailability::Unavailable);
    };
    let difference = v2_basis_bps - provider_basis_bps;
    if !provider_basis_bps.is_finite() || !difference.is_finite() {
        limitations.insert(LimitationCode::ArithmeticOverflow);
        return (None, ObservationAvailability::Unavailable);
    }
    (Some(difference), ObservationAvailability::Authoritative)
}

fn merge_limitations(target: &mut LimitationSet, source: LimitationSet) {
    for limitation in source.iter() {
        target.insert(limitation);
    }
}
