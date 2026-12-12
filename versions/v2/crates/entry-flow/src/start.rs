//! Start of the chain: only when the settings ask for it, never real.
use v2_execution_port::ShadowExecution;
use v2_operation_settings::{DirectionMode, ExecutionChoice, SharedOperationSnapshot};
use v2_risk_simulation::OpenState;
use v2_runtime_core::UnixMicros;

use crate::chain::NAME;
use crate::{EntryFlow, LedgerStart, session};

/// Why the chain did not start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartError {
    /// `execution.mode = real`: readable, never runnable.
    RealExecutionDisabled,
    /// The persisted position could not be resumed.
    NotRecovered,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::RealExecutionDisabled => "real execution disabled",
            Self::NotRecovered => "the persisted position could not be resumed",
        })
    }
}

/// The chain over the shadow port, continuing `resumed` when a previous
/// process left a position open. `None` unless `direction.mode = measure`
/// and `execution.mode = shadow`; `real` is refused. The limit ledger
/// starts as `ledger` says: replayed, or blocking when it was rejected.
pub fn start(
    settings: SharedOperationSnapshot,
    now_us: UnixMicros,
    resumed: Option<&OpenState>,
    ledger: &LedgerStart,
) -> Result<Option<EntryFlow<ShadowExecution>>, StartError> {
    match settings.execution.mode {
        ExecutionChoice::Real => return Err(StartError::RealExecutionDisabled),
        ExecutionChoice::Off => return Ok(None),
        ExecutionChoice::Shadow => {}
    }
    if settings.direction.host.mode != DirectionMode::Measure {
        return Ok(None);
    }
    let session = session(&settings, now_us, ledger);
    let port = match resumed {
        Some(state) => {
            ShadowExecution::resume(session, NAME, state).map_err(|_| StartError::NotRecovered)?
        }
        None => ShadowExecution::new(session),
    };
    let flow = EntryFlow::over(settings, port);
    Ok(Some(match resumed {
        Some(state) => flow.resuming(state.last_seen_us),
        None => flow,
    }))
}
