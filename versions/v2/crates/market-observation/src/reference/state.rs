use v2_runtime_core::UnixMicros;

use super::{
    AdmittedReferenceFact, CurrentFundingFact, DivergencePolicy, EstimatedSettlementPriceFact,
    FundingPolicyAdjustmentSample, IndexPriceFact, MarkIndexPremiumReducer, MarkPriceFact,
    PerpetualTradePriceFact, PriceDivergenceAssessment, ProviderBasisCandidate,
    ProviderBasisPeriodError, ProviderBasisPeriodReducer, ProviderBasisPeriodSnapshot,
    ProviderBasisPolicy, ProviderBasisSample, ReferenceAdmission, ReferenceFact,
    ReferenceFactBatch, SpotPerpetualBasisReducer, SpotTradePriceFact,
};
use crate::{ObservationFamily, PairIdentity, ProviderSampleIdentity, ReferenceSourceQuality};

pub const REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION: u16 = 1;
pub(in crate::reference) mod continuation;
pub use continuation::{ReferenceContinuationError, ReferenceContinuationState};

/// Validation failure owned by the bounded reference-state reducer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceStateError {
    SettingsMismatch,
    NonCausal,
    InvalidFact,
    Period(ProviderBasisPeriodError),
}

/// Complete immutable reference state consumed by persistence and operators.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceObservationSnapshot {
    pub schema_version: u16,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub published_at_us: UnixMicros,
    pub latest_admission: Option<ReferenceAdmission>,
    pub spot_trade: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    pub perpetual_trade: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    pub mark: Option<AdmittedReferenceFact<MarkPriceFact>>,
    pub index: Option<AdmittedReferenceFact<IndexPriceFact>>,
    pub estimated_settlement: Option<AdmittedReferenceFact<EstimatedSettlementPriceFact>>,
    pub current_funding: Option<AdmittedReferenceFact<CurrentFundingFact>>,
    pub funding_policy: Option<AdmittedReferenceFact<FundingPolicyAdjustmentSample>>,
    pub funding_policy_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    pub provider_basis_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    pub spot_perpetual_basis: PriceDivergenceAssessment,
    pub mark_index_premium: PriceDivergenceAssessment,
    pub periods: ProviderBasisPeriodSnapshot,
}

/// O(1), fixed-state owner for latest facts and exact provider-period boundaries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceObservationReducer {
    settings_revision: u64,
    settings_fingerprint: u64,
    pair: PairIdentity,
    divergence_policy: DivergencePolicy,
    periods: ProviderBasisPeriodReducer,
    last_admission: Option<ReferenceAdmission>,
    spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    mark: Option<AdmittedReferenceFact<MarkPriceFact>>,
    index: Option<AdmittedReferenceFact<IndexPriceFact>>,
    settlement: Option<AdmittedReferenceFact<EstimatedSettlementPriceFact>>,
    funding: Option<AdmittedReferenceFact<CurrentFundingFact>>,
    funding_policy: Option<AdmittedReferenceFact<FundingPolicyAdjustmentSample>>,
    funding_policy_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    provider_basis_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
}

impl ReferenceObservationReducer {
    #[must_use]
    pub const fn new(
        settings_revision: u64,
        settings_fingerprint: u64,
        pair: PairIdentity,
        divergence_policy: DivergencePolicy,
        provider_policy: ProviderBasisPolicy,
    ) -> Self {
        Self {
            settings_revision,
            settings_fingerprint,
            pair,
            divergence_policy,
            periods: ProviderBasisPeriodReducer::new(provider_policy),
            last_admission: None,
            spot: None,
            perpetual: None,
            mark: None,
            index: None,
            settlement: None,
            funding: None,
            funding_policy: None,
            funding_policy_quality: None,
            provider_basis_quality: None,
        }
    }

    pub fn accept_fact(
        &mut self,
        fact: ReferenceFact,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        self.accept_facts([fact], admission)
    }

    pub fn accept_batch(
        &mut self,
        batch: &ReferenceFactBatch,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        self.accept_facts(batch.iter().copied(), admission)
    }

    pub fn accept_provider_candidate(
        &mut self,
        candidate: ProviderBasisCandidate,
        admission: ReferenceAdmission,
    ) -> Result<ProviderBasisSample, ReferenceStateError> {
        self.validate_admission(admission)?;
        self.validate_identity(candidate.identity, admission)?;
        let mut next = *self;
        let sample = next
            .periods
            .accept(candidate, admission)
            .map_err(ReferenceStateError::Period)?;
        next.last_admission = Some(admission);
        *self = next;
        Ok(sample)
    }

    pub fn accept_source_quality(
        &mut self,
        quality: ReferenceSourceQuality,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        self.validate_admission(admission)?;
        self.validate_identity(quality.identity, admission)?;
        if !quality.is_semantically_valid() {
            return Err(ReferenceStateError::InvalidFact);
        }
        let admitted = AdmittedReferenceFact {
            fact: quality,
            admission,
        };
        match quality.family {
            ObservationFamily::FundingPolicy => self.funding_policy_quality = Some(admitted),
            ObservationFamily::ProviderBasis => self.provider_basis_quality = Some(admitted),
            _ => return Err(ReferenceStateError::InvalidFact),
        }
        self.last_admission = Some(admission);
        Ok(())
    }

    pub fn on_timer(&mut self, timer_us: UnixMicros) -> Result<(), ReferenceStateError> {
        self.periods
            .on_timer(timer_us)
            .map_err(ReferenceStateError::Period)
    }

    /// Admits a timer turn only when it creates a new immutable checkpoint.
    pub fn accept_timer(
        &mut self,
        timer_us: UnixMicros,
        admission: ReferenceAdmission,
    ) -> Result<bool, ReferenceStateError> {
        self.validate_admission(admission)?;
        if timer_us > admission.admission_time_us {
            return Err(ReferenceStateError::NonCausal);
        }
        let mut next = *self;
        let before = next.periods.snapshot(timer_us).checkpoints;
        next.periods
            .on_timer(timer_us)
            .map_err(ReferenceStateError::Period)?;
        let changed = before != next.periods.snapshot(timer_us).checkpoints;
        if changed {
            next.last_admission = Some(admission);
            *self = next;
        }
        Ok(changed)
    }

    #[must_use]
    pub fn snapshot(&self, published_at_us: UnixMicros) -> ReferenceObservationSnapshot {
        ReferenceObservationSnapshot {
            schema_version: REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION,
            settings_revision: self.settings_revision,
            settings_fingerprint: self.settings_fingerprint,
            published_at_us,
            latest_admission: self.last_admission,
            spot_trade: self.spot,
            perpetual_trade: self.perpetual,
            mark: self.mark,
            index: self.index,
            estimated_settlement: self.settlement,
            current_funding: self.funding,
            funding_policy: self.funding_policy,
            funding_policy_quality: self.funding_policy_quality,
            provider_basis_quality: self.provider_basis_quality,
            spot_perpetual_basis: SpotPerpetualBasisReducer::new(self.divergence_policy).assess(
                self.spot.as_ref().map(|value| &value.fact),
                self.perpetual.as_ref().map(|value| &value.fact),
                published_at_us,
            ),
            mark_index_premium: MarkIndexPremiumReducer::new(self.divergence_policy).assess(
                self.mark.as_ref().map(|value| &value.fact),
                self.index.as_ref().map(|value| &value.fact),
                published_at_us,
            ),
            periods: self.periods.snapshot(published_at_us),
        }
    }

    fn accept_facts(
        &mut self,
        facts: impl IntoIterator<Item = ReferenceFact>,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        self.validate_admission(admission)?;
        let mut next = *self;
        for fact in facts {
            next.validate_identity(fact.identity(), admission)?;
            next.apply_fact(fact, admission)?;
        }
        next.last_admission = Some(admission);
        *self = next;
        Ok(())
    }

    fn apply_fact(
        &mut self,
        fact: ReferenceFact,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        macro_rules! store {
            ($slot:ident, $value:expr) => {{
                self.$slot = Some(AdmittedReferenceFact {
                    fact: $value,
                    admission,
                });
            }};
        }
        match fact {
            ReferenceFact::SpotTrade(value) => {
                self.periods
                    .accept_spot(value, admission)
                    .map_err(ReferenceStateError::Period)?;
                store!(spot, value);
            }
            ReferenceFact::PerpetualTrade(value) => {
                self.periods
                    .accept_perpetual(value, admission)
                    .map_err(ReferenceStateError::Period)?;
                store!(perpetual, value);
            }
            ReferenceFact::Mark(value) => store!(mark, value),
            ReferenceFact::Index(value) => store!(index, value),
            ReferenceFact::EstimatedSettlement(value) => store!(settlement, value),
            ReferenceFact::CurrentFunding(value) => store!(funding, value),
            ReferenceFact::FundingPolicy(value) => store!(funding_policy, value),
            ReferenceFact::ProviderBasis(value) => {
                if value.admission != admission {
                    return Err(ReferenceStateError::NonCausal);
                }
                self.periods
                    .apply_persisted(value)
                    .map_err(ReferenceStateError::Period)?;
            }
        }
        Ok(())
    }

    fn validate_admission(&self, admission: ReferenceAdmission) -> Result<(), ReferenceStateError> {
        if self.last_admission.is_some_and(|prior| {
            admission.admission_time_us < prior.admission_time_us
                || admission.admission_ordinal <= prior.admission_ordinal
        }) {
            Err(ReferenceStateError::NonCausal)
        } else {
            Ok(())
        }
    }

    fn validate_identity(
        &self,
        identity: ProviderSampleIdentity,
        admission: ReferenceAdmission,
    ) -> Result<(), ReferenceStateError> {
        let source = identity.source;
        if source.settings_revision != self.settings_revision
            || source.settings_fingerprint != self.settings_fingerprint
            || source.pair != self.pair
        {
            Err(ReferenceStateError::SettingsMismatch)
        } else if identity.receive_time_us > admission.admission_time_us {
            Err(ReferenceStateError::NonCausal)
        } else {
            Ok(())
        }
    }
}
