//! Actual cold OI owner state; never captures mutable publication overlays or handles.
use super::history::{HistoricalTupleLedger, continuation::HistoricalLedgerState};
use super::{HistoricalOpenInterestDatasetStatus, OpenInterestOwner, OpenInterestPolicy};
use crate::observation_pipeline::shell_state::ShellStateError;
use v2_market_observation::OpenInterestContinuationState;
use v2_runtime_core::SharedSettingsSnapshot;
pub(in crate::observation_pipeline) mod codec;
pub(super) mod rebind;
mod validation;
use rebind::OpenInterestRebind;

/// Complete actual domain, independent history/clock, ledger and audit baseline.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct OpenInterestShellState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub domain: OpenInterestContinuationState,
    pub policy: OpenInterestPolicy,
    pub history: HistoricalOpenInterestDatasetStatus,
    pub enabled: bool,
    pub assessed_at_us: u64,
    pub history_ledger: HistoricalLedgerState,
    pub audit_accounted: u64,
}
impl OpenInterestShellState {
    pub const SCHEMA_VERSION: u32 = 1;
}
impl TryFrom<(&OpenInterestOwner, &SharedSettingsSnapshot, u64)> for OpenInterestShellState {
    type Error = ShellStateError;
    /// Actual stored full Settings are retained. No snapshot(), refresh or handle query.
    fn try_from(
        (owner, expected, cut): (&OpenInterestOwner, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        let state = Self {
            schema_version: Self::SCHEMA_VERSION,
            settings: owner.settings.clone(),
            domain: owner.reducer.export_continuation(&owner.settings, cut)?,
            policy: owner.policy,
            history: owner.history,
            enabled: owner.enabled,
            assessed_at_us: owner.assessed_at_us,
            history_ledger: HistoricalLedgerState::try_from((
                &owner.history_ledger,
                &owner.settings,
                cut,
            ))?,
            audit_accounted: owner.audit_accounted,
        };
        validation::state(&state, expected, cut)?;
        Ok(state)
    }
}
impl
    TryFrom<(
        OpenInterestShellState,
        &SharedSettingsSnapshot,
        u64,
        OpenInterestRebind<'_>,
    )> for OpenInterestOwner
{
    type Error = ShellStateError;
    /// Cold construction with explicit LIVE handles; no serialization or rebinding of queues.
    fn try_from(
        (state, expected, cut, live): (
            OpenInterestShellState,
            &SharedSettingsSnapshot,
            u64,
            OpenInterestRebind<'_>,
        ),
    ) -> Result<Self, Self::Error> {
        let reducer = validation::state(&state, expected, cut)?;
        live.validate(state.audit_accounted)?;
        let history_ledger =
            HistoricalTupleLedger::try_from((state.history_ledger, expected, cut))?;
        Ok(Self {
            point_witness: super::OpenInterestPointWitness::new(expected),
            reducer,
            mark_floor: state.domain.selected_mark.map(|(identity, _)| identity),
            policy: state.policy,
            history: state.history,
            enabled: state.enabled,
            settings: expected.clone(),
            assessed_at_us: state.assessed_at_us,
            history_ledger,
            audit_accounted: state.audit_accounted,
            current_status: live.current_status,
            history_supervisor: live.history_supervisor,
            audit: live.audit,
        })
    }
}
#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
