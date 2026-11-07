mod codec;
mod identity_codec;
mod replay;

use v2_market_observation::{
    PriceDivergenceAssessment, ProviderBasisBoundaryCheckpoint,
    ProviderBasisReconciliationAssessment, ProviderSampleIdentity, ReferenceAdmission,
    ReferenceObservationSnapshot,
};

pub(super) use codec::{decode_reference_context, encode_reference_context};
pub use replay::{ReferenceReplayError, replay_reference_records};

/// Exact identity and owner admission selected for one immutable boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceInputRecord {
    pub identity: ProviderSampleIdentity,
    pub admission: ReferenceAdmission,
}

/// Persistence-sized summary of one immutable Spot/Perpetual boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceBoundaryRecord {
    pub period_end_us: u64,
    pub spot: Option<ReferenceInputRecord>,
    pub perpetual: Option<ReferenceInputRecord>,
    pub basis: PriceDivergenceAssessment,
}

impl From<ProviderBasisBoundaryCheckpoint> for ReferenceBoundaryRecord {
    fn from(value: ProviderBasisBoundaryCheckpoint) -> Self {
        Self {
            period_end_us: value.period_end_us,
            spot: value.spot.map(|input| ReferenceInputRecord {
                identity: input.fact.identity,
                admission: input.admission,
            }),
            perpetual: value.perpetual.map(|input| ReferenceInputRecord {
                identity: input.fact.identity,
                admission: input.admission,
            }),
            basis: value.basis,
        }
    }
}

/// Versioned R1 trailer attached only to reference rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceRecordContext {
    pub admission: ReferenceAdmission,
    pub stale_after_us: u64,
    pub max_cross_source_skew_us: u64,
    pub spot_perpetual_basis: Option<PriceDivergenceAssessment>,
    pub mark_index_premium: Option<PriceDivergenceAssessment>,
    pub boundary: Option<ReferenceBoundaryRecord>,
    pub provider_reconciliation: Option<ProviderBasisReconciliationAssessment>,
}

impl ReferenceRecordContext {
    #[must_use]
    pub const fn new(
        admission: ReferenceAdmission,
        stale_after_us: u64,
        max_cross_source_skew_us: u64,
    ) -> Self {
        Self {
            admission,
            stale_after_us,
            max_cross_source_skew_us,
            spot_perpetual_basis: None,
            mark_index_premium: None,
            boundary: None,
            provider_reconciliation: None,
        }
    }

    #[must_use]
    pub fn from_snapshot(
        admission: ReferenceAdmission,
        stale_after_us: u64,
        max_cross_source_skew_us: u64,
        snapshot: &ReferenceObservationSnapshot,
    ) -> Self {
        let boundary = snapshot
            .periods
            .checkpoints
            .iter()
            .flatten()
            .max_by_key(|value| value.period_end_us)
            .copied()
            .map(ReferenceBoundaryRecord::from);
        Self {
            admission,
            stale_after_us,
            max_cross_source_skew_us,
            spot_perpetual_basis: Some(snapshot.spot_perpetual_basis),
            mark_index_premium: Some(snapshot.mark_index_premium),
            boundary,
            provider_reconciliation: snapshot.periods.latest_reconciliation,
        }
    }
}

pub(super) fn payload_is_compatible(payload: v2_market_observation::ObservationPayload) -> bool {
    matches!(
        payload,
        v2_market_observation::ObservationPayload::ExecutedTrade { .. }
            | v2_market_observation::ObservationPayload::ExecutedTradeRpi { .. }
            | v2_market_observation::ObservationPayload::ReferencePrice { .. }
            | v2_market_observation::ObservationPayload::FundingPolicy { .. }
            | v2_market_observation::ObservationPayload::ProviderBasis { .. }
            | v2_market_observation::ObservationPayload::ReferenceCheckpoint { .. }
            | v2_market_observation::ObservationPayload::ReferenceSourceQuality(_)
    )
}

pub(super) fn payload_requires_context(payload: v2_market_observation::ObservationPayload) -> bool {
    matches!(
        payload,
        v2_market_observation::ObservationPayload::FundingPolicy { .. }
            | v2_market_observation::ObservationPayload::ProviderBasis { .. }
            | v2_market_observation::ObservationPayload::ReferenceCheckpoint { .. }
            | v2_market_observation::ObservationPayload::ReferenceSourceQuality(_)
    )
}
