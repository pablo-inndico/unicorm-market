use super::*;
mod validation;

/// Actual pending clock, eligible input slots and all three immutable boundaries.
/// No timer/fact replay or current-price recomputation is used to restore it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundaryCheckpointContinuationState {
    pub policy: ProviderBasisPolicy,
    pub latest_spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    pub latest_perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    pub frozen: [Option<ProviderBasisBoundaryCheckpoint>; 3],
    pub next_boundary_us: Option<UnixMicros>,
}

impl BoundaryCheckpointReducer {
    pub(in crate::reference) fn export_state(&self) -> BoundaryCheckpointContinuationState {
        BoundaryCheckpointContinuationState {
            policy: self.policy,
            latest_spot: self.latest_spot,
            latest_perpetual: self.latest_perpetual,
            frozen: self.checkpoints,
            next_boundary_us: self.next_boundary_us,
        }
    }
    pub(in crate::reference) fn restore_state(state: BoundaryCheckpointContinuationState) -> Self {
        Self {
            policy: state.policy,
            latest_spot: state.latest_spot,
            latest_perpetual: state.latest_perpetual,
            checkpoints: state.frozen,
            next_boundary_us: state.next_boundary_us,
        }
    }
}
