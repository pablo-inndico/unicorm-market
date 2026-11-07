use super::*;
mod validation;

/// All three original provider tuples/revisions plus the exact checkpoint owner.
/// Nested state is validated only through the versioned Reference root boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisContinuationState {
    pub policy: ProviderBasisPolicy,
    pub retained: [Option<ProviderBasisSample>; 3],
    pub last_admission: Option<ReferenceAdmission>,
    pub checkpoints: BoundaryCheckpointContinuationState,
}

impl ProviderBasisPeriodReducer {
    pub(in crate::reference) fn export_state(&self) -> ProviderBasisContinuationState {
        ProviderBasisContinuationState {
            policy: self.policy,
            retained: self.periods.map(|slot| slot.map(|value| value.sample)),
            last_admission: self.last_admission,
            checkpoints: self.checkpoints.export_state(),
        }
    }
    pub(in crate::reference) fn restore_state(state: ProviderBasisContinuationState) -> Self {
        Self {
            policy: state.policy,
            periods: state
                .retained
                .map(|slot| slot.map(|sample| PeriodState { sample })),
            last_admission: state.last_admission,
            checkpoints: BoundaryCheckpointReducer::restore_state(state.checkpoints),
        }
    }
}
