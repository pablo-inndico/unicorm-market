//! Legacy operator decoding plus additive closed source-edit tokens.
use v2_runtime_core::OperatorCommand;

pub(crate) fn decode_command(line: &str) -> Option<OperatorCommand> {
    match line {
        "PAIR_NEXT" => Some(OperatorCommand::CyclePair),
        "APPLY" => Some(OperatorCommand::Apply),
        "OPEN" => Some(OperatorCommand::Open),
        "CLOSE" => Some(OperatorCommand::Close),
        "DEPTH_NEXT" => Some(OperatorCommand::CycleBookDepth),
        "DEPTH_TOGGLE" => Some(OperatorCommand::ToggleDepthSubscription),
        "MARKET_TOGGLE" => Some(OperatorCommand::ToggleMarketData),
        "RECORDING_OFF" => Some(OperatorCommand::DisableDatasetRecording),
        "FUNDING_POLICY_TOGGLE" => Some(OperatorCommand::ToggleFundingPolicySampler),
        "PROVIDER_BASIS_TOGGLE" => Some(OperatorCommand::ToggleProviderBasisSampler),
        "FUNDING_POLICY_POLL_NEXT" => Some(OperatorCommand::CycleFundingPolicyPoll),
        "FUNDING_POLICY_STALE_NEXT" => Some(OperatorCommand::CycleFundingPolicyStale),
        "PROVIDER_BASIS_POLL_NEXT" => Some(OperatorCommand::CycleProviderBasisPoll),
        "PROVIDER_BASIS_STALE_NEXT" => Some(OperatorCommand::CycleProviderBasisStale),
        value if value.starts_with("LEV|") => {
            value[4..].parse().ok().map(OperatorCommand::AdjustLeverage)
        }
        _ => v2_runtime_core::decode_global_account_policy_edit(line)
            .map(OperatorCommand::EditGlobalAccountPolicy)
            .or_else(|| {
                v2_runtime_core::decode_top_account_policy_edit(line)
                    .map(OperatorCommand::EditTopAccountPolicy)
            })
            .or_else(|| {
                v2_runtime_core::decode_top_position_policy_edit(line)
                    .map(OperatorCommand::EditTopPositionPolicy)
            })
            .or_else(|| {
                v2_runtime_core::decode_observation_switch(line)
                    .map(OperatorCommand::ToggleObservationSource)
            }),
    }
}
