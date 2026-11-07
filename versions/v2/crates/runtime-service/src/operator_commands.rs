use v2_runtime_core::{
    BookDepth, FileSettingsRepository, MarketSubscription, OperatorCommand, OperatorSnapshot,
    SessionState, SettingsCandidate, SettingsPort, SettingsRepository, SharedSettingsSnapshot,
};

use crate::{RuntimeState, operator_projection::OperatorProjection, snapshot};

pub(crate) fn execute(
    state: &mut RuntimeState,
    command: OperatorCommand,
    projection: &OperatorProjection,
) -> Result<OperatorSnapshot, String> {
    #[cfg(test)]
    let mut unchanged = false;
    #[cfg(not(test))]
    let unchanged = false;
    match command {
        OperatorCommand::EditGlobalAccountPolicy(edit) => {
            crate::operator_positioning::stage_closed(state, edit)?
        }
        OperatorCommand::CyclePair => {
            require_closed(state)?;
            let pair = match state.staged.pair().as_str() {
                "BTCUSDT" => "ETHUSDT",
                "ETHUSDT" => "SOLUSDT",
                _ => "BTCUSDT",
            };
            state
                .staged
                .set_pair(pair)
                .map_err(|error| format!("{error:?}"))?;
        }
        OperatorCommand::AdjustLeverage(delta) => {
            require_closed(state)?;
            state.staged.leverage = (state.staged.leverage + delta).clamp(1.0, 10.0);
        }
        #[cfg(test)]
        OperatorCommand::Apply => {
            let previous = state
                .settings
                .accepted_snapshot()
                .as_ref()
                .map(|snapshot| snapshot.fingerprint());
            let accepted = state
                .settings
                .apply_persisted(state.staged.clone(), &state.repository)
                .map_err(|error| format!("{error:?}"))?;
            state.runtime.apply_settings_snapshot(accepted);
            if let Some(observation) = state.runtime.market_observation() {
                projection.try_publish(observation);
            }
            let current = state
                .settings
                .accepted_snapshot()
                .as_ref()
                .map(|snapshot| snapshot.fingerprint());
            unchanged = previous == current;
        }
        #[cfg(not(test))]
        OperatorCommand::Apply => {
            return Err("apply must run through the off-path persistence handler".to_owned());
        }
        OperatorCommand::Open => {
            let loaded = state
                .settings
                .open_session()
                .map_err(|error| format!("{error:?}"))?;
            state.runtime.apply_settings_snapshot(loaded);
        }
        OperatorCommand::Close => {
            state
                .settings
                .close_session()
                .map_err(|error| format!("{error:?}"))?;
        }
        OperatorCommand::CycleBookDepth => {
            require_closed(state)?;
            state.staged.book_depth = match state.staged.book_depth {
                BookDepth::L1 => BookDepth::L5,
                BookDepth::L5 => BookDepth::L10,
                BookDepth::L10 => BookDepth::L20,
                BookDepth::L20 => BookDepth::L50,
                BookDepth::L50 => BookDepth::L100,
                BookDepth::L100 => BookDepth::L500,
                BookDepth::L500 => BookDepth::L1000,
                BookDepth::L1000 => BookDepth::L1,
            };
        }
        OperatorCommand::ToggleDepthSubscription => {
            require_closed(state)?;
            if state
                .staged
                .subscriptions
                .contains(&MarketSubscription::Depth)
            {
                state
                    .staged
                    .subscriptions
                    .retain(|subscription| *subscription != MarketSubscription::Depth);
            } else {
                state.staged.subscriptions.push(MarketSubscription::Depth);
            }
        }
        OperatorCommand::ToggleMarketData => {
            require_closed(state)?;
            state.market_enabled = !state.market_enabled;
        }
        OperatorCommand::DisableDatasetRecording => {
            require_closed(state)?;
            crate::online_settings::stage_memory_only(&mut state.staged);
        }
        OperatorCommand::ToggleFundingPolicySampler => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.funding_policy_sampler_enabled = !policy.funding_policy_sampler_enabled;
        }
        OperatorCommand::ToggleProviderBasisSampler => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.provider_basis_sampler_enabled = !policy.provider_basis_sampler_enabled;
        }
        OperatorCommand::CycleFundingPolicyPoll => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.funding_policy_poll_us = cycle(
                policy.funding_policy_poll_us,
                &[60_000_000, 300_000_000, 600_000_000],
            );
            policy.funding_policy_stale_after_us = policy
                .funding_policy_stale_after_us
                .max(policy.funding_policy_poll_us);
        }
        OperatorCommand::CycleFundingPolicyStale => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.funding_policy_stale_after_us = cycle_at_least(
                policy.funding_policy_stale_after_us,
                policy.funding_policy_poll_us,
                &[300_000_000, 900_000_000, 1_800_000_000],
            );
        }
        OperatorCommand::CycleProviderBasisPoll => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.provider_basis_poll_us = cycle(
                policy.provider_basis_poll_us,
                &[30_000_000, 60_000_000, 300_000_000],
            );
            policy.provider_basis_stale_after_us = policy
                .provider_basis_stale_after_us
                .max(policy.provider_basis_poll_us);
        }
        OperatorCommand::CycleProviderBasisStale => {
            require_closed(state)?;
            let policy = &mut state.staged.observation_policy;
            policy.provider_basis_stale_after_us = cycle_at_least(
                policy.provider_basis_stale_after_us,
                policy.provider_basis_poll_us,
                &[300_000_000, 600_000_000, 900_000_000],
            );
        }
    }
    state.status = command_status(state, command, unchanged);
    Ok(snapshot(state, projection.snapshot(), projection.drops()))
}

pub(crate) struct ApplyPlan {
    settings: SettingsPort,
    candidate: SettingsCandidate,
    repository: FileSettingsRepository,
    previous_fingerprint: Option<u64>,
}

pub(crate) fn prepare_apply(state: &RuntimeState) -> Result<ApplyPlan, String> {
    require_closed(state)?;
    Ok(ApplyPlan {
        settings: state.settings.clone(),
        candidate: state.staged.clone(),
        repository: state.repository.clone(),
        previous_fingerprint: state
            .settings
            .accepted_snapshot()
            .as_ref()
            .map(|snapshot| snapshot.fingerprint()),
    })
}

impl ApplyPlan {
    pub(crate) fn persist(self) -> Result<(SharedSettingsSnapshot, Option<u64>), String> {
        let repository = self.repository.clone();
        self.persist_with_repository(&repository)
    }

    pub(crate) fn persist_with_repository(
        self,
        repository: &dyn SettingsRepository,
    ) -> Result<(SharedSettingsSnapshot, Option<u64>), String> {
        let accepted = self
            .settings
            .apply_persisted(self.candidate, repository)
            .map_err(|error| format!("{error:?}"))?;
        Ok((accepted, self.previous_fingerprint))
    }
}

pub(crate) fn commit_apply(
    state: &mut RuntimeState,
    accepted: SharedSettingsSnapshot,
    previous_fingerprint: Option<u64>,
    projection: &OperatorProjection,
) -> OperatorSnapshot {
    state.runtime.apply_settings_snapshot(accepted);
    if let Some(observation) = state.runtime.market_observation() {
        projection.try_publish(observation);
    }
    let unchanged = previous_fingerprint
        == state
            .settings
            .accepted_snapshot()
            .as_ref()
            .map(|snapshot| snapshot.fingerprint());
    state.status = command_status(state, OperatorCommand::Apply, unchanged);
    snapshot(state, projection.snapshot(), projection.drops())
}

pub(super) fn require_closed(state: &RuntimeState) -> Result<(), String> {
    if state.settings.state() == SessionState::Open {
        Err("settings locked while OPEN".to_owned())
    } else {
        Ok(())
    }
}

fn command_status(state: &RuntimeState, command: OperatorCommand, unchanged: bool) -> String {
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
        | OperatorCommand::EditGlobalAccountPolicy(_) => {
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

fn cycle(current: u64, values: &[u64]) -> u64 {
    values
        .iter()
        .position(|value| *value == current)
        .map_or(values[0], |index| values[(index + 1) % values.len()])
}

fn cycle_at_least(current: u64, minimum: u64, values: &[u64]) -> u64 {
    let next = cycle(current, values);
    values
        .iter()
        .copied()
        .cycle()
        .skip_while(|value| *value != next)
        .find(|value| *value >= minimum)
        .unwrap_or(minimum)
}
