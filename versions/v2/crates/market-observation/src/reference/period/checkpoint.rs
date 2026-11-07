use v2_runtime_core::UnixMicros;

use super::{ProviderBasisPeriodError, ProviderBasisPolicy};
use crate::{
    DivergencePolicy, PerpetualTradePriceFact, PriceDivergenceAssessment,
    SpotPerpetualBasisReducer, SpotTradePriceFact,
};

const PERIOD_US: u64 = 300_000_000;
const RETAINED: usize = 3;
mod continuation;
pub use continuation::BoundaryCheckpointContinuationState;

/// One fact paired with the owner-local admission that made it checkpoint-eligible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdmittedReferenceFact<T> {
    pub fact: T,
    pub admission: crate::ReferenceAdmission,
}

/// Immutable Spot/Perpetual assessment frozen at an exact five-minute boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisBoundaryCheckpoint {
    pub period_end_us: UnixMicros,
    pub spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    pub perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    pub basis: PriceDivergenceAssessment,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoundaryCheckpointReducer {
    policy: ProviderBasisPolicy,
    latest_spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    latest_perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    checkpoints: [Option<ProviderBasisBoundaryCheckpoint>; RETAINED],
    next_boundary_us: Option<UnixMicros>,
}

impl BoundaryCheckpointReducer {
    pub(super) const fn new(policy: ProviderBasisPolicy) -> Self {
        Self {
            policy,
            latest_spot: None,
            latest_perpetual: None,
            checkpoints: [None; RETAINED],
            next_boundary_us: None,
        }
    }

    pub(super) fn before_input(
        &mut self,
        admission_time_us: UnixMicros,
    ) -> Result<(), ProviderBasisPeriodError> {
        let Some(due) = strict_prior_boundary(admission_time_us) else {
            return Ok(());
        };
        self.close_through(due)
    }

    pub(super) fn ensure_provider_boundary(&mut self, period_end_us: UnixMicros) {
        if self.next_boundary_us.is_none() {
            self.next_boundary_us = Some(period_end_us);
        }
    }

    pub(super) fn observe_spot(
        &mut self,
        fact: SpotTradePriceFact,
        admission: crate::ReferenceAdmission,
    ) -> Result<(), ProviderBasisPeriodError> {
        self.before_input(admission.admission_time_us)?;
        self.latest_spot = Some(AdmittedReferenceFact { fact, admission });
        self.schedule_from(admission.admission_time_us)
    }

    pub(super) fn observe_perpetual(
        &mut self,
        fact: PerpetualTradePriceFact,
        admission: crate::ReferenceAdmission,
    ) -> Result<(), ProviderBasisPeriodError> {
        self.before_input(admission.admission_time_us)?;
        self.latest_perpetual = Some(AdmittedReferenceFact { fact, admission });
        self.schedule_from(admission.admission_time_us)
    }

    pub(super) fn on_timer(
        &mut self,
        timer_us: UnixMicros,
    ) -> Result<(), ProviderBasisPeriodError> {
        self.close_through(timer_us - timer_us % PERIOD_US)
    }

    pub(super) const fn checkpoints(&self) -> [Option<ProviderBasisBoundaryCheckpoint>; RETAINED] {
        self.checkpoints
    }

    pub(super) fn checkpoint_at(
        &self,
        period_end_us: UnixMicros,
    ) -> Option<ProviderBasisBoundaryCheckpoint> {
        self.checkpoints
            .iter()
            .flatten()
            .copied()
            .find(|value| value.period_end_us == period_end_us)
    }

    fn schedule_from(&mut self, time_us: UnixMicros) -> Result<(), ProviderBasisPeriodError> {
        if self.next_boundary_us.is_some() {
            return Ok(());
        }
        let remainder = time_us % PERIOD_US;
        self.next_boundary_us = Some(if remainder == 0 {
            time_us
        } else {
            time_us
                .checked_add(PERIOD_US - remainder)
                .ok_or(ProviderBasisPeriodError::ArithmeticOverflow)?
        });
        Ok(())
    }

    fn close_through(&mut self, due_us: UnixMicros) -> Result<(), ProviderBasisPeriodError> {
        let Some(mut next) = self.next_boundary_us else {
            return Ok(());
        };
        if next > due_us {
            return Ok(());
        }
        let due_count = (due_us - next) / PERIOD_US + 1;
        if due_count > RETAINED as u64 {
            next = due_us - (RETAINED as u64 - 1) * PERIOD_US;
        }
        for _ in 0..RETAINED {
            if next > due_us {
                break;
            }
            self.push(self.freeze(next));
            next = next
                .checked_add(PERIOD_US)
                .ok_or(ProviderBasisPeriodError::ArithmeticOverflow)?;
        }
        self.next_boundary_us = Some(next);
        Ok(())
    }

    fn freeze(&self, period_end_us: UnixMicros) -> ProviderBasisBoundaryCheckpoint {
        let spot = eligible_spot(self.latest_spot, period_end_us);
        let perpetual = eligible_perpetual(self.latest_perpetual, period_end_us);
        let policy = DivergencePolicy::new(
            self.policy.stale_after_us,
            self.policy.max_cross_source_skew_us,
        )
        .expect("provider policy validates positive freshness");
        let basis = SpotPerpetualBasisReducer::new(policy).assess(
            spot.as_ref().map(|value| &value.fact),
            perpetual.as_ref().map(|value| &value.fact),
            period_end_us,
        );
        ProviderBasisBoundaryCheckpoint {
            period_end_us,
            spot,
            perpetual,
            basis,
        }
    }

    fn push(&mut self, checkpoint: ProviderBasisBoundaryCheckpoint) {
        if let Some(slot) = self.checkpoints.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(checkpoint);
            return;
        }
        self.checkpoints.rotate_left(1);
        self.checkpoints[RETAINED - 1] = Some(checkpoint);
    }
}

fn strict_prior_boundary(time_us: UnixMicros) -> Option<UnixMicros> {
    if time_us == 0 {
        return None;
    }
    let boundary = time_us - time_us % PERIOD_US;
    if boundary == time_us {
        boundary.checked_sub(PERIOD_US)
    } else {
        Some(boundary)
    }
}

fn eligible_spot(
    value: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    boundary_us: UnixMicros,
) -> Option<AdmittedReferenceFact<SpotTradePriceFact>> {
    value.filter(|value| {
        value.admission.admission_time_us <= boundary_us
            && value.fact.identity.event_time_us <= boundary_us
    })
}

fn eligible_perpetual(
    value: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    boundary_us: UnixMicros,
) -> Option<AdmittedReferenceFact<PerpetualTradePriceFact>> {
    value.filter(|value| {
        value.admission.admission_time_us <= boundary_us
            && value.fact.identity.event_time_us <= boundary_us
    })
}
