use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use v2_runtime_core::{
    GlobalAccountPolicyEdit, OperatorCommand, encode_global_account_policy_edit,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ControlResolution {
    Dispatch(OperatorCommand),
    Denied(&'static str),
}

pub(crate) fn classify_key(panel: usize, key: KeyEvent) -> Option<ControlResolution> {
    if key.code == KeyCode::Char('p') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(scoped(
            panel,
            2,
            OperatorCommand::ToggleMarketData,
            "market feed",
        ));
    }

    let (required_panel, command, name) = match key.code {
        KeyCode::F(n @ 2..=8) => (
            2,
            OperatorCommand::ToggleObservationSource(
                v2_runtime_core::ObservationSwitch::ALL[usize::from(n - 2)],
            ),
            "observation source",
        ),
        KeyCode::Char('u') => (
            2,
            OperatorCommand::EditTopAccountPolicy(v2_runtime_core::TopAccountPolicyEdit::Toggle),
            "top-account sampler",
        ),
        KeyCode::Char('U') => (
            2,
            OperatorCommand::EditTopAccountPolicy(v2_runtime_core::TopAccountPolicyEdit::CyclePoll),
            "top-account cadence",
        ),
        KeyCode::Char('I') => (
            2,
            OperatorCommand::EditTopAccountPolicy(
                v2_runtime_core::TopAccountPolicyEdit::CycleMaxAge,
            ),
            "top-account max age",
        ),
        KeyCode::Char('v') => (
            2,
            OperatorCommand::EditTopPositionPolicy(v2_runtime_core::TopPositionPolicyEdit::Toggle),
            "top-position sampler",
        ),
        KeyCode::Char('V') => (
            2,
            OperatorCommand::EditTopPositionPolicy(
                v2_runtime_core::TopPositionPolicyEdit::CyclePoll,
            ),
            "top-position cadence",
        ),
        KeyCode::Char('Y') => (
            2,
            OperatorCommand::EditTopPositionPolicy(
                v2_runtime_core::TopPositionPolicyEdit::CycleMaxAge,
            ),
            "top-position max age",
        ),
        KeyCode::Char('g') => (
            2,
            OperatorCommand::EditGlobalAccountPolicy(GlobalAccountPolicyEdit::Toggle),
            "global-account sampler",
        ),
        KeyCode::Char('J') => (
            2,
            OperatorCommand::EditGlobalAccountPolicy(GlobalAccountPolicyEdit::CyclePoll),
            "global-account cadence",
        ),
        KeyCode::Char('K') => (
            2,
            OperatorCommand::EditGlobalAccountPolicy(GlobalAccountPolicyEdit::CycleMaxAge),
            "global-account max age",
        ),
        KeyCode::Char('m') => (
            2,
            OperatorCommand::DisableDatasetRecording,
            "memory-only settings",
        ),
        KeyCode::Char('p') => (2, OperatorCommand::CyclePair, "pair selector"),
        KeyCode::Char('+') | KeyCode::Char('l') => {
            (2, OperatorCommand::AdjustLeverage(1.0), "leverage")
        }
        KeyCode::Char('-') | KeyCode::Char('h') => {
            (2, OperatorCommand::AdjustLeverage(-1.0), "leverage")
        }
        KeyCode::Char('d') => (2, OperatorCommand::CycleBookDepth, "book depth"),
        KeyCode::Char('t') => (
            2,
            OperatorCommand::ToggleDepthSubscription,
            "depth subscription",
        ),
        KeyCode::Char('f') => (
            2,
            OperatorCommand::ToggleFundingPolicySampler,
            "funding-policy sampler",
        ),
        KeyCode::Char('b') => (
            2,
            OperatorCommand::ToggleProviderBasisSampler,
            "provider-basis sampler",
        ),
        KeyCode::Char('F') => (
            2,
            OperatorCommand::CycleFundingPolicyPoll,
            "funding-policy cadence",
        ),
        KeyCode::Char('G') => (
            2,
            OperatorCommand::CycleFundingPolicyStale,
            "funding-policy freshness",
        ),
        KeyCode::Char('B') => (
            2,
            OperatorCommand::CycleProviderBasisPoll,
            "provider-basis cadence",
        ),
        KeyCode::Char('N') => (
            2,
            OperatorCommand::CycleProviderBasisStale,
            "provider-basis freshness",
        ),
        KeyCode::Char('a') => (2, OperatorCommand::Apply, "apply settings"),
        KeyCode::Char('o') => (0, OperatorCommand::Open, "open session"),
        KeyCode::Char('x') => (0, OperatorCommand::Close, "close session"),
        _ => return None,
    };
    Some(scoped(panel, required_panel, command, name))
}

fn scoped(
    selected_panel: usize,
    required_panel: usize,
    command: OperatorCommand,
    name: &'static str,
) -> ControlResolution {
    if selected_panel == required_panel {
        ControlResolution::Dispatch(command)
    } else {
        ControlResolution::Denied(name)
    }
}

pub(crate) fn wire_command(command: OperatorCommand) -> String {
    match command {
        OperatorCommand::ToggleObservationSource(edit) => {
            v2_runtime_core::encode_observation_switch(edit).into()
        }
        OperatorCommand::EditTopAccountPolicy(edit) => {
            v2_runtime_core::encode_top_account_policy_edit(edit).into()
        }
        OperatorCommand::EditTopPositionPolicy(edit) => {
            v2_runtime_core::encode_top_position_policy_edit(edit).into()
        }
        OperatorCommand::EditGlobalAccountPolicy(edit) => {
            encode_global_account_policy_edit(edit).into()
        }
        OperatorCommand::CyclePair => "PAIR_NEXT".to_owned(),
        OperatorCommand::AdjustLeverage(delta) => format!("LEV|{delta}"),
        OperatorCommand::Apply => "APPLY".to_owned(),
        OperatorCommand::Open => "OPEN".to_owned(),
        OperatorCommand::Close => "CLOSE".to_owned(),
        OperatorCommand::CycleBookDepth => "DEPTH_NEXT".to_owned(),
        OperatorCommand::ToggleDepthSubscription => "DEPTH_TOGGLE".to_owned(),
        OperatorCommand::ToggleMarketData => "MARKET_TOGGLE".to_owned(),
        OperatorCommand::DisableDatasetRecording => "RECORDING_OFF".to_owned(),
        OperatorCommand::ToggleFundingPolicySampler => "FUNDING_POLICY_TOGGLE".to_owned(),
        OperatorCommand::ToggleProviderBasisSampler => "PROVIDER_BASIS_TOGGLE".to_owned(),
        OperatorCommand::CycleFundingPolicyPoll => "FUNDING_POLICY_POLL_NEXT".to_owned(),
        OperatorCommand::CycleFundingPolicyStale => "FUNDING_POLICY_STALE_NEXT".to_owned(),
        OperatorCommand::CycleProviderBasisPoll => "PROVIDER_BASIS_POLL_NEXT".to_owned(),
        OperatorCommand::CycleProviderBasisStale => "PROVIDER_BASIS_STALE_NEXT".to_owned(),
    }
}

/// The decision panel: after Analysis when it is built, else after Audit.
pub(crate) const DECISION_PANEL: usize = if cfg!(feature = "roadmap-6-analysis") {
    6
} else {
    5
};

/// The Shadows panel: the shadow positions of the run, after Decision.
pub(crate) const SHADOWS_PANEL: usize = DECISION_PANEL + 1;

/// The panels the navigation lists, in order. The earlier Analysis panel
/// and Audit / replay are not listed: the Decision panel shows the flow
/// that decides now.
pub(crate) const LISTED: [usize; 6] = [0, 1, 2, 3, DECISION_PANEL, SHADOWS_PANEL];

/// The panel at `position` of the navigation list, the last one beyond it.
pub(crate) fn listed_panel(position: usize) -> usize {
    LISTED[position.min(LISTED.len() - 1)]
}

/// Where `panel` stands in the navigation list; `None` when not listed.
pub(crate) fn list_position(panel: usize) -> Option<usize> {
    LISTED.iter().position(|listed| *listed == panel)
}

pub(crate) fn panel_name(panel: usize) -> &'static str {
    if panel == DECISION_PANEL {
        return "Decision";
    }
    if panel == SHADOWS_PANEL {
        return "Shadows";
    }
    match panel {
        0 => "Overview",
        1 => "Market data",
        2 => "Settings",
        3 => "Runtime health",
        #[cfg(feature = "roadmap-6-analysis")]
        5 => "Analysis",
        _ => "Audit / replay",
    }
}

pub(crate) fn action_hint(panel: usize) -> &'static str {
    if panel == SHADOWS_PANEL {
        return "Shadows: read-only table of the shadow positions · refreshed every 2 s · 1-6 panels · q quit";
    }
    if panel == DECISION_PANEL {
        return "Decision: read-only view of the running flow · refreshed every 2 s · 1-5 panels · q quit";
    }
    match panel {
        0 => "Overview: o open · x close · 1-5 panels · Tab focus · q quit",
        1 => "Market data: snapshot-only · Tab focus · q quit",
        2 => {
            "Settings: F10 book analysis · F9 positioning · s sources · m memory-only · p pair · Ctrl+P market feed · f/b samplers · F/G/B/N cadence/freshness · g/J/K global · u/U/I top accounts · v/V/Y top positions · a apply · q quit"
        }
        3 => "Runtime health: snapshot-only · Tab focus · q quit",
        _ => "Audit / replay: snapshot-only · Tab focus · q quit",
    }
}
