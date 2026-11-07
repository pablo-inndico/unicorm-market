use v2_runtime_core::{PriceQuotePerBase, Ratio, UnixMicros};

use super::{
    BasisContractType, PerpetualTradePriceFact, ProviderBasisPeriod, ProviderBasisRecordKind,
    ProviderBasisSample, ReferenceAdmission, SpotTradePriceFact,
};
use crate::ProviderSampleIdentity;

const RETAINED_PERIODS: usize = 3;

mod checkpoint;
mod continuation;
mod provider;
mod reconciliation;
pub use continuation::ProviderBasisContinuationState;

use checkpoint::BoundaryCheckpointReducer;
pub use checkpoint::{
    AdmittedReferenceFact, BoundaryCheckpointContinuationState, ProviderBasisBoundaryCheckpoint,
};
use provider::{
    accepted_sample, closure_time, outside_retention_sample, period_end, same_period_identity,
    same_tuple, validate_candidate, validate_causal_successor, validate_owner_admission,
    validate_price_fact,
};
pub use reconciliation::ProviderBasisReconciliationAssessment;
use reconciliation::reconcile;

/// Closure policy for one provider-basis period owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProviderBasisPolicy {
    pub stale_after_us: u64,
    pub max_cross_source_skew_us: u64,
}

impl ProviderBasisPolicy {
    pub const fn new(
        stale_after_us: u64,
        max_cross_source_skew_us: u64,
    ) -> Result<Self, ProviderBasisPeriodError> {
        if stale_after_us == 0 {
            return Err(ProviderBasisPeriodError::InvalidValue);
        }
        Ok(Self {
            stale_after_us,
            max_cross_source_skew_us,
        })
    }
}

/// Canonical provider tuple before the period owner assigns revision metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisCandidate {
    pub identity: ProviderSampleIdentity,
    pub contract_type: BasisContractType,
    pub period: ProviderBasisPeriod,
    pub period_start_us: UnixMicros,
    pub index_price: PriceQuotePerBase,
    pub futures_price: PriceQuotePerBase,
    pub absolute_basis: PriceQuotePerBase,
    pub basis_rate: Ratio,
    pub annualized_basis_rate: Option<Ratio>,
}

/// Deterministic provider-period validation failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderBasisPeriodError {
    InvalidIdentity,
    InvalidValue,
    NonCausal,
    ArithmeticOverflow,
    PersistedRecordMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PeriodState {
    sample: ProviderBasisSample,
}

/// Bounded provider-period state exposed to persistence and replay tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisPeriodSnapshot {
    pub published_at_us: UnixMicros,
    pub retained_periods: usize,
    pub latest: Option<ProviderBasisSample>,
    pub retained_checkpoints: usize,
    pub checkpoints: [Option<ProviderBasisBoundaryCheckpoint>; RETAINED_PERIODS],
    pub latest_reconciliation: Option<ProviderBasisReconciliationAssessment>,
}

/// Pure fixed-capacity owner for provider value revisions and confirmations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisPeriodReducer {
    policy: ProviderBasisPolicy,
    periods: [Option<PeriodState>; RETAINED_PERIODS],
    last_admission: Option<ReferenceAdmission>,
    checkpoints: BoundaryCheckpointReducer,
}

impl ProviderBasisPeriodReducer {
    #[must_use]
    pub const fn new(policy: ProviderBasisPolicy) -> Self {
        Self {
            policy,
            periods: [None; RETAINED_PERIODS],
            last_admission: None,
            checkpoints: BoundaryCheckpointReducer::new(policy),
        }
    }

    pub fn accept(
        &mut self,
        candidate: ProviderBasisCandidate,
        admission: ReferenceAdmission,
    ) -> Result<ProviderBasisSample, ProviderBasisPeriodError> {
        validate_candidate(candidate, admission)?;
        validate_owner_admission(self.last_admission, admission)?;
        let period_end = period_end(candidate)?;
        let closure = closure_time(period_end, self.policy)?;
        let closed = candidate.identity.receive_time_us >= closure;
        if let Some(index) = self.find_period(candidate) {
            let prior = self.periods[index].expect("located period exists").sample;
            validate_causal_successor(prior, candidate, admission)?;
            let equal = same_tuple(prior, candidate);
            let revision = if equal {
                prior.provider_period_revision
            } else {
                Some(
                    prior
                        .provider_period_revision
                        .expect("retained periods always carry a revision")
                        .checked_add(1)
                        .ok_or(ProviderBasisPeriodError::ArithmeticOverflow)?,
                )
            };
            let sample = accepted_sample(candidate, admission, revision, equal, closed);
            self.checkpoints.ensure_provider_boundary(period_end);
            self.checkpoints.before_input(admission.admission_time_us)?;
            self.periods[index] = Some(PeriodState { sample });
            self.last_admission = Some(admission);
            return Ok(sample);
        }

        let sample = accepted_sample(candidate, admission, Some(1), false, closed);
        if let Some(index) = self.periods.iter().position(Option::is_none) {
            self.checkpoints.ensure_provider_boundary(period_end);
            self.checkpoints.before_input(admission.admission_time_us)?;
            self.periods[index] = Some(PeriodState { sample });
            self.sort_periods();
            self.last_admission = Some(admission);
            return Ok(sample);
        }
        let oldest = self.periods[0]
            .expect("full period state has oldest")
            .sample;
        if candidate.period_start_us < oldest.period_start_us {
            let sample = outside_retention_sample(candidate, admission, closed);
            self.checkpoints.before_input(admission.admission_time_us)?;
            self.last_admission = Some(admission);
            return Ok(sample);
        }
        self.checkpoints.ensure_provider_boundary(period_end);
        self.checkpoints.before_input(admission.admission_time_us)?;
        self.periods[0] = Some(PeriodState { sample });
        self.sort_periods();
        self.last_admission = Some(admission);
        Ok(sample)
    }

    /// Admits one Spot execution used only for future immutable boundaries.
    pub fn accept_spot(
        &mut self,
        fact: SpotTradePriceFact,
        admission: ReferenceAdmission,
    ) -> Result<(), ProviderBasisPeriodError> {
        validate_price_fact(
            fact.identity,
            fact.price,
            admission,
            crate::MarketFamily::Spot,
            crate::SourceRoute::SpotPublicTrade,
        )?;
        validate_owner_admission(self.last_admission, admission)?;
        self.checkpoints.observe_spot(fact, admission)?;
        self.last_admission = Some(admission);
        Ok(())
    }

    /// Admits one perpetual execution used only for future immutable boundaries.
    pub fn accept_perpetual(
        &mut self,
        fact: PerpetualTradePriceFact,
        admission: ReferenceAdmission,
    ) -> Result<(), ProviderBasisPeriodError> {
        validate_price_fact(
            fact.identity,
            fact.price,
            admission,
            crate::MarketFamily::UsdM,
            crate::SourceRoute::FuturesPublicTrade,
        )?;
        validate_owner_admission(self.last_admission, admission)?;
        self.checkpoints.observe_perpetual(fact, admission)?;
        self.last_admission = Some(admission);
        Ok(())
    }

    /// Freezes every still-retainable five-minute boundary due at this timer turn.
    pub fn on_timer(&mut self, timer_us: UnixMicros) -> Result<(), ProviderBasisPeriodError> {
        self.checkpoints.on_timer(timer_us)
    }

    /// Replays one persisted row and rejects invented revisions or closure state.
    pub fn apply_persisted(
        &mut self,
        persisted: ProviderBasisSample,
    ) -> Result<(), ProviderBasisPeriodError> {
        let candidate = ProviderBasisCandidate {
            identity: persisted.identity,
            contract_type: persisted.contract_type,
            period: persisted.period,
            period_start_us: persisted.period_start_us,
            index_price: persisted.index_price,
            futures_price: persisted.futures_price,
            absolute_basis: persisted.absolute_basis,
            basis_rate: persisted.basis_rate,
            annualized_basis_rate: persisted.annualized_basis_rate,
        };
        let actual = self.accept(candidate, persisted.admission)?;
        if actual == persisted {
            Ok(())
        } else {
            Err(ProviderBasisPeriodError::PersistedRecordMismatch)
        }
    }

    #[must_use]
    pub fn snapshot(&self, published_at_us: UnixMicros) -> ProviderBasisPeriodSnapshot {
        let checkpoints = self.checkpoints.checkpoints();
        let latest = self
            .periods
            .iter()
            .flatten()
            .map(|state| state.sample)
            .max_by_key(|sample| (sample.period_start_us, sample.provider_period_revision));
        let matching_checkpoint = latest.and_then(|sample| {
            sample
                .period_start_us
                .checked_add(sample.period.duration_us())
                .and_then(|end| self.checkpoints.checkpoint_at(end))
        });
        ProviderBasisPeriodSnapshot {
            published_at_us,
            retained_periods: self.periods.iter().flatten().count(),
            latest,
            retained_checkpoints: checkpoints.iter().flatten().count(),
            checkpoints,
            latest_reconciliation: reconcile(latest, matching_checkpoint),
        }
    }

    fn find_period(&self, candidate: ProviderBasisCandidate) -> Option<usize> {
        self.periods.iter().position(|state| {
            state.is_some_and(|state| same_period_identity(state.sample, candidate))
        })
    }

    fn sort_periods(&mut self) {
        self.periods
            .sort_by_key(|state| state.map_or((0, 0), |state| (1, state.sample.period_start_us)));
    }
}
