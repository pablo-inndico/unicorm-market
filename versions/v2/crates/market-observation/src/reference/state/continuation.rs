use super::*;
use crate::ProviderBasisContinuationState;
use v2_runtime_core::SharedSettingsSnapshot;
pub(in crate::reference) mod facts;
mod validation;

/// Complete in-memory Reference state, not Rust-layout serialization or a
/// public snapshot rebuild. Float bits/options and original array order matter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceContinuationState {
    pub schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub pair: PairIdentity,
    pub divergence_policy: DivergencePolicy,
    pub periods: ProviderBasisContinuationState,
    pub last_admission: Option<ReferenceAdmission>,
    pub spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    pub perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    pub mark: Option<AdmittedReferenceFact<MarkPriceFact>>,
    pub index: Option<AdmittedReferenceFact<IndexPriceFact>>,
    pub settlement: Option<AdmittedReferenceFact<EstimatedSettlementPriceFact>>,
    pub funding: Option<AdmittedReferenceFact<CurrentFundingFact>>,
    pub funding_policy: Option<AdmittedReferenceFact<FundingPolicyAdjustmentSample>>,
    pub funding_policy_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    pub provider_basis_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
}

/// First invalid field and optional fixed-array index; never provider authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceContinuationError {
    pub path: &'static str,
    pub index: Option<usize>,
}
impl std::fmt::Display for ReferenceContinuationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "invalid Reference state at {} ({:?})",
            self.path, self.index
        )
    }
}
impl std::error::Error for ReferenceContinuationError {}
impl ReferenceContinuationError {
    pub(in crate::reference) fn ensure(
        valid: bool,
        path: &'static str,
        index: Option<usize>,
    ) -> Result<(), Self> {
        if valid {
            Ok(())
        } else {
            Err(Self { path, index })
        }
    }
}

impl ReferenceContinuationState {
    /// State vocabulary version; not permission to write a wire/seed format.
    pub const SCHEMA_VERSION: u32 = 1;
    /// Content-only check, not Settings allocation/fence/storage authentication.
    #[must_use]
    pub fn is_genuinely_empty(&self) -> bool {
        self.schema_version == Self::SCHEMA_VERSION
            && self.divergence_policy.stale_after_us > 0
            && self.periods.policy.stale_after_us > 0
            && *self
                == ReferenceObservationReducer::new(
                    self.settings_revision,
                    self.settings_fingerprint,
                    self.pair,
                    self.divergence_policy,
                    self.periods.policy,
                )
                .continuation_state()
    }
}

impl ReferenceObservationReducer {
    /// Copies actual private state without advancing timers or refreshing facts.
    /// The cut is Unix microseconds, not queue age or a processing ordinal.
    pub fn export_continuation(
        &self,
        settings: &SharedSettingsSnapshot,
        boundary_admission_us: u64,
    ) -> Result<ReferenceContinuationState, ReferenceContinuationError> {
        let state = self.continuation_state();
        validation::validate(&state, settings, boundary_admission_us)?;
        Ok(state)
    }

    /// Validates before constructing a new reducer; never mutates a live owner.
    /// Full Settings provenance is not original-allocation authentication.
    pub fn restore_continuation(
        state: ReferenceContinuationState,
        settings: &SharedSettingsSnapshot,
        boundary_admission_us: u64,
    ) -> Result<Self, ReferenceContinuationError> {
        validation::validate(&state, settings, boundary_admission_us)?;
        Ok(Self {
            settings_revision: state.settings_revision,
            settings_fingerprint: state.settings_fingerprint,
            pair: state.pair,
            divergence_policy: state.divergence_policy,
            periods: ProviderBasisPeriodReducer::restore_state(state.periods),
            last_admission: state.last_admission,
            spot: state.spot,
            perpetual: state.perpetual,
            mark: state.mark,
            index: state.index,
            settlement: state.settlement,
            funding: state.funding,
            funding_policy: state.funding_policy,
            funding_policy_quality: state.funding_policy_quality,
            provider_basis_quality: state.provider_basis_quality,
        })
    }

    fn continuation_state(&self) -> ReferenceContinuationState {
        ReferenceContinuationState {
            schema_version: ReferenceContinuationState::SCHEMA_VERSION,
            settings_revision: self.settings_revision,
            settings_fingerprint: self.settings_fingerprint,
            pair: self.pair,
            divergence_policy: self.divergence_policy,
            periods: self.periods.export_state(),
            last_admission: self.last_admission,
            spot: self.spot,
            perpetual: self.perpetual,
            mark: self.mark,
            index: self.index,
            settlement: self.settlement,
            funding: self.funding,
            funding_policy: self.funding_policy,
            funding_policy_quality: self.funding_policy_quality,
            provider_basis_quality: self.provider_basis_quality,
        }
    }
}

#[cfg(test)]
#[path = "continuation_fixture_spec.rs"]
mod fixture;
#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
#[cfg(test)]
#[path = "continuation_validation_spec.rs"]
mod validation_spec;
