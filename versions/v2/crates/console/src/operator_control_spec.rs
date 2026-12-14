use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use v2_runtime_core::OperatorCommand;

use crate::operator_control::{ControlResolution, classify_key, wire_command};

#[test]
fn memory_only_command_is_settings_scoped_and_uses_the_typed_protocol() {
    let input = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE);
    assert_eq!(
        classify_key(2, input),
        Some(ControlResolution::Dispatch(
            OperatorCommand::DisableDatasetRecording
        ))
    );
    assert_eq!(
        classify_key(0, input),
        Some(ControlResolution::Denied("memory-only settings"))
    );
    assert_eq!(
        wire_command(OperatorCommand::DisableDatasetRecording),
        "RECORDING_OFF"
    );
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn ctrl_p_dispatches_market_toggle_only_from_settings() {
    let ctrl_p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);

    assert_eq!(
        classify_key(2, ctrl_p),
        Some(ControlResolution::Dispatch(
            OperatorCommand::ToggleMarketData
        ))
    );
    assert_eq!(
        classify_key(0, ctrl_p),
        Some(ControlResolution::Denied("market feed"))
    );
}

#[test]
fn settings_and_session_controls_are_workspace_scoped() {
    let cases = [
        (2, key(KeyCode::Char('p')), OperatorCommand::CyclePair),
        (
            2,
            key(KeyCode::Char('+')),
            OperatorCommand::AdjustLeverage(1.0),
        ),
        (
            2,
            key(KeyCode::Char('-')),
            OperatorCommand::AdjustLeverage(-1.0),
        ),
        (2, key(KeyCode::Char('d')), OperatorCommand::CycleBookDepth),
        (
            2,
            key(KeyCode::Char('t')),
            OperatorCommand::ToggleDepthSubscription,
        ),
        (
            2,
            key(KeyCode::Char('f')),
            OperatorCommand::ToggleFundingPolicySampler,
        ),
        (
            2,
            key(KeyCode::Char('b')),
            OperatorCommand::ToggleProviderBasisSampler,
        ),
        (
            2,
            key(KeyCode::Char('F')),
            OperatorCommand::CycleFundingPolicyPoll,
        ),
        (
            2,
            key(KeyCode::Char('N')),
            OperatorCommand::CycleProviderBasisStale,
        ),
        (2, key(KeyCode::Char('a')), OperatorCommand::Apply),
        (0, key(KeyCode::Char('o')), OperatorCommand::Open),
        (0, key(KeyCode::Char('x')), OperatorCommand::Close),
    ];

    for (panel, input, expected) in cases {
        assert_eq!(
            classify_key(panel, input),
            Some(ControlResolution::Dispatch(expected))
        );
    }

    assert_eq!(
        classify_key(1, key(KeyCode::Char('a'))),
        Some(ControlResolution::Denied("apply settings"))
    );
    assert_eq!(classify_key(2, key(KeyCode::Char('q'))), None);
}

#[test]
fn typed_commands_keep_the_existing_runtime_wire_contract() {
    assert_eq!(
        wire_command(OperatorCommand::ToggleMarketData),
        "MARKET_TOGGLE"
    );
    assert_eq!(wire_command(OperatorCommand::Apply), "APPLY");
    assert_eq!(wire_command(OperatorCommand::Open), "OPEN");
    assert_eq!(wire_command(OperatorCommand::Close), "CLOSE");
    assert_eq!(
        wire_command(OperatorCommand::ToggleFundingPolicySampler),
        "FUNDING_POLICY_TOGGLE"
    );
    assert_eq!(
        wire_command(OperatorCommand::CycleProviderBasisPoll),
        "PROVIDER_BASIS_POLL_NEXT"
    );
    assert_eq!(
        wire_command(OperatorCommand::AdjustLeverage(-1.0)),
        "LEV|-1"
    );
}

#[test]
fn the_navigation_lists_decision_and_not_analysis_or_audit() {
    use crate::operator_control::{
        DECISION_PANEL, LISTED, list_position, listed_panel, panel_name,
    };
    let names: Vec<&str> = LISTED.iter().map(|panel| panel_name(*panel)).collect();
    assert!(!names.contains(&"Analysis"), "{names:?}");
    assert!(!names.contains(&"Audit / replay"), "{names:?}");
    assert_eq!(names.last(), Some(&"Shadows"));
    assert_eq!(listed_panel(4), DECISION_PANEL);
    assert_eq!(
        listed_panel(99),
        crate::operator_control::SHADOWS_PANEL,
        "beyond the list is its last panel"
    );
    assert_eq!(list_position(DECISION_PANEL), Some(4));
}
