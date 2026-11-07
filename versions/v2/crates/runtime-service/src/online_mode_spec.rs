//! Settings transaction proof for memory-only online operation.
use crate::*;
use std::sync::atomic::{AtomicU64, Ordering};
use v2_runtime_core::{SessionState, SharedSettingsSnapshot};
static NEXT: AtomicU64 = AtomicU64::new(1);

fn state() -> RuntimeState {
    let settings = SettingsPort::new();
    let mut staged = SettingsCandidate::minimal("BTCUSDT");
    staged.observation_policy.current_open_interest_bridge = true;
    staged.observation_policy.companion_recording_enabled = true;
    RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 2),
        settings,
        staged,
        repository: FileSettingsRepository::new(std::env::temp_dir().join(format!(
            "v2-online-mode-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))),
        status: "test".into(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    }
}
fn save(state: &mut RuntimeState, projection: &OperatorProjection) -> SharedSettingsSnapshot {
    let (accepted, previous) = prepare_apply(state).unwrap().persist().unwrap();
    let saved = accepted.clone();
    commit_apply(state, accepted, previous, projection);
    saved
}
#[test]
fn memory_mode_uses_production_apply_and_preserves_shared_snapshot_and_hash_deduplication() {
    let mut state = state();
    let projection = OperatorProjection::start();
    let before = save(&mut state, &projection);
    let mut expected = state.staged.clone();
    expected.dataset_policy.enabled = false;
    expected.observation_policy.companion_recording_enabled = false;
    execute(
        &mut state,
        OperatorCommand::DisableDatasetRecording,
        &projection,
    )
    .unwrap();
    assert_eq!(state.staged, expected);
    let staged_view = snapshot(
        &state,
        v2_runtime_core::MarketVisualSnapshot::unavailable(0),
        0,
    );
    assert!(
        !staged_view.recorder_reason.contains("OFF"),
        "staged flags leaked into applied policy"
    );
    assert!(Arc::ptr_eq(
        &before,
        &state.settings.accepted_snapshot().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &before,
        state.runtime.applied_settings_snapshot().unwrap()
    ));
    let saved = save(&mut state, &projection);
    let context = state.runtime.context_snapshot();
    assert_eq!(
        (context.fast.coverage_bps, context.slow.coverage_bps),
        (0, 0)
    );
    assert!(!context.fast.ready && !context.slow.ready);
    assert_ne!(saved.fingerprint(), before.fingerprint());
    assert!(Arc::ptr_eq(
        &saved,
        state.runtime.applied_settings_snapshot().unwrap()
    ));
    let again = save(&mut state, &projection);
    assert_eq!(again.revision(), saved.revision());
    assert_eq!(again.fingerprint(), saved.fingerprint());
    execute(&mut state, OperatorCommand::Open, &projection).unwrap();
    assert!(Arc::ptr_eq(
        &saved,
        &state.settings.runtime_snapshot().unwrap()
    ));
    let staged = state.staged.clone();
    assert!(
        execute(
            &mut state,
            OperatorCommand::DisableDatasetRecording,
            &projection
        )
        .is_err()
    );
    assert_eq!(state.settings.state(), SessionState::Open);
    assert_eq!(state.staged, staged);
    execute(&mut state, OperatorCommand::Close, &projection).unwrap();
}
#[test]
fn recording_policy_display_uses_applied_snapshot_and_preserves_recorder_errors() {
    let mut state = state();
    let projection = OperatorProjection::start();
    crate::online_settings::stage_memory_only(&mut state.staged);
    let unpublished = snapshot(
        &state,
        v2_runtime_core::MarketVisualSnapshot::unavailable(0),
        0,
    );
    assert!(!unpublished.recorder_reason.contains("OFF"));
    save(&mut state, &projection);
    let applied = snapshot(
        &state,
        v2_runtime_core::MarketVisualSnapshot::unavailable(0),
        0,
    );
    assert!(applied.recorder_reason.contains("OFF by applied Settings"));
    let accepted = state.runtime.applied_settings_snapshot();
    let reason =
        crate::operator_snapshot_support::recording_reason(accepted, Some("writer failed".into()));
    assert!(reason.contains("OFF") && reason.contains("writer failed"));
}
#[test]
fn recording_command_extends_the_protocol_without_changing_existing_commands() {
    assert_eq!(
        decode_command("RECORDING_OFF"),
        Some(OperatorCommand::DisableDatasetRecording)
    );
    assert_eq!(
        decode_command("MARKET_TOGGLE"),
        Some(OperatorCommand::ToggleMarketData)
    );
    assert_eq!(decode_command("RECORDING_ON"), None);
}

#[test]
fn mixed_stored_recording_flags_remain_explicit_without_normalization() {
    let mut state = state();
    let projection = OperatorProjection::start();
    state.staged.dataset_policy.enabled = false;
    state.staged.observation_policy.companion_recording_enabled = true;
    let saved = save(&mut state, &projection);
    assert!(!saved.candidate().dataset_policy.enabled);
    assert!(
        saved
            .candidate()
            .observation_policy
            .companion_recording_enabled
    );
    let view = snapshot(
        &state,
        v2_runtime_core::MarketVisualSnapshot::unavailable(0),
        0,
    );
    assert!(view.recorder_reason.contains("companion requested"));
}
