//! Existing operator status text, isolated from command execution.
use crate::RuntimeState;
use v2_runtime_core::OperatorCommand;

pub(super) fn command_status(
    state: &RuntimeState,
    command: OperatorCommand,
    unchanged: bool,
) -> String {
    let revision = state
        .settings
        .accepted_snapshot()
        .as_ref()
        .map_or(0, |snapshot| snapshot.revision());
    let fingerprint = state
        .settings
        .accepted_snapshot()
        .as_ref()
        .map_or(0, |snapshot| snapshot.fingerprint());
    match command {
        OperatorCommand::Apply if unchanged => {
            format!("unchanged revision {revision} · fingerprint/hash {fingerprint}")
        }
        OperatorCommand::Apply => {
            format!("saved revision {revision} · fingerprint/hash {fingerprint}")
        }
        OperatorCommand::Open => {
            format!("session OPEN · locked revision {revision} · fingerprint/hash {fingerprint}")
        }
        OperatorCommand::Close => "session CLOSED · settings editable".to_owned(),
        OperatorCommand::CyclePair
        | OperatorCommand::AdjustLeverage(_)
        | OperatorCommand::CycleBookDepth
        | OperatorCommand::ToggleDepthSubscription
        | OperatorCommand::ToggleFundingPolicySampler
        | OperatorCommand::ToggleProviderBasisSampler
        | OperatorCommand::CycleFundingPolicyPoll
        | OperatorCommand::CycleFundingPolicyStale
        | OperatorCommand::CycleProviderBasisPoll
        | OperatorCommand::CycleProviderBasisStale
        | OperatorCommand::EditGlobalAccountPolicy(_)
        | OperatorCommand::EditTopAccountPolicy(_)
        | OperatorCommand::EditTopPositionPolicy(_)
        | OperatorCommand::ToggleObservationSource(_) => {
            "settings staged; press a to persist and generate a new fingerprint".to_owned()
        }
        OperatorCommand::DisableDatasetRecording => {
            "memory-only staged; press a to save the complete Settings snapshot".to_owned()
        }
        OperatorCommand::ToggleMarketData => format!(
            "market feed {}",
            if state.market_enabled {
                "ENABLED"
            } else {
                "DISABLED"
            }
        ),
    }
}
