use super::*;
use std::sync::Arc;
#[cfg(feature = "roadmap-5e")]
use v2_runtime_core::SettingsRepository;
use v2_runtime_core::{
    FileSettingsRepository, OperatorCommand, SessionRuntime, SettingsCandidate, SettingsPort,
};
fn state() -> RuntimeState {
    let settings = SettingsPort::new();
    RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 2),
        settings,
        staged: SettingsCandidate::minimal("BTCUSDT"),
        repository: FileSettingsRepository::new("unused-source-control.snapshot"),
        status: "test".into(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    }
}
const TOKENS: [&str; 7] = [
    "OBS_TRADES_TOGGLE",
    "OBS_RPI_TOGGLE",
    "OBS_REFERENCE_TOGGLE",
    "OBS_OI_TOGGLE",
    "OBS_LIQUIDATIONS_TOGGLE",
    "OBS_HISTORY_TOGGLE",
    "OBS_DISPLAY_TOGGLE",
];
#[test]
fn required_wire_tokens_reach_typed_backend_commands() {
    for (edit, token) in ObservationSwitch::ALL.into_iter().zip(TOKENS) {
        assert_eq!(
            crate::decode_command(token),
            Some(OperatorCommand::ToggleObservationSource(edit))
        );
    }
    for token in [
        "OBS_UNKNOWN_TOGGLE",
        "OBS_TRADES_TOGGLE\n",
        "OBS_TRADES_TOGGLE|1",
    ] {
        assert_eq!(crate::decode_command(token), None);
    }
}
#[cfg(feature = "roadmap-5e")]
#[test]
fn required_closed_toggle_changes_only_named_existing_flag() {
    let mut s = state();
    for (i, edit) in ObservationSwitch::ALL.into_iter().enumerate() {
        let before = s.staged.clone();
        stage_closed(&mut s, edit).unwrap();
        let values = flags(&s.staged.observation_policy);
        assert_eq!(values[i], !flags(&before.observation_policy)[i]);
        let old = &before.observation_policy;
        let mut restored = s.staged.clone();
        let p = &mut restored.observation_policy;
        match edit {
            ObservationSwitch::ExecutedTrades => {
                p.executed_trade_bridge = old.executed_trade_bridge
            }
            ObservationSwitch::RpiDepth => p.rpi_depth_source = old.rpi_depth_source,
            ObservationSwitch::ReferencePrices => {
                p.reference_price_bridge = old.reference_price_bridge
            }
            ObservationSwitch::CurrentOpenInterest => {
                p.current_open_interest_bridge = old.current_open_interest_bridge
            }
            ObservationSwitch::ForcedLiquidations => {
                p.forced_liquidation_bridge = old.forced_liquidation_bridge
            }
            ObservationSwitch::HistoricalOpenInterest => {
                p.historical_open_interest_sampler = old.historical_open_interest_sampler
            }
            ObservationSwitch::OperatorAppendix => {
                p.operator_appendix_enabled = old.operator_appendix_enabled
            }
        }
        assert_eq!(restored, before, "unrelated Settings changed for {edit:?}");
        stage_closed(&mut s, edit).unwrap();
        assert_eq!(s.staged, before);
        assert!(s.runtime.applied_settings_snapshot().is_none());
        assert!(!s.market_enabled);
    }
}
#[test]
fn projection_keeps_staged_applied_and_unavailable_identities_distinct() {
    let mut s = state();
    let first = project(&s, 12).unwrap();
    assert_eq!(first.applied_enabled, None);
    let accepted = s.settings.apply(s.staged.clone()).unwrap();
    s.runtime.apply_settings_snapshot(accepted.clone());
    s.staged.observation_policy.executed_trade_bridge = true;
    s.market_enabled = true;
    let view = project(&s, 42).unwrap();
    assert_eq!(
        view.staged_enabled,
        [true, false, false, false, false, false, false]
    );
    assert_eq!(view.applied_enabled, Some([false; 7]));
    assert_eq!(view.applied_revision, Some(accepted.revision()));
    assert_eq!(view.applied_fingerprint, Some(accepted.fingerprint()));
    assert_eq!(view.assessed_at_us, 42);
    assert!(view.capture_enabled);
    assert_eq!(view.runtime_supported, cfg!(feature = "roadmap-5e"));
    let lock = Mutex::new(s);
    let guard = lock.lock().unwrap();
    assert!(query(&lock).unwrap_err().contains("delayed"));
    drop(guard);
    let wire = query(&lock).unwrap();
    let restored = v2_runtime_core::decode_observation_controls(&wire).unwrap();
    assert_eq!(restored.staged_enabled, view.staged_enabled);
    assert_eq!(restored.applied_enabled, view.applied_enabled);
}
#[test]
fn open_session_rejects_every_edit_without_candidate_or_arc_mutation() {
    let mut s = state();
    let accepted = s.settings.apply(s.staged.clone()).unwrap();
    s.runtime.apply_settings_snapshot(accepted.clone());
    s.settings.open_session().unwrap();
    let before = s.staged.clone();
    for edit in ObservationSwitch::ALL {
        assert!(stage_closed(&mut s, edit).unwrap_err().contains("locked"));
        assert_eq!(s.staged, before);
        assert!(Arc::ptr_eq(
            &accepted,
            s.runtime.applied_settings_snapshot().unwrap()
        ));
    }
}
#[cfg(not(feature = "roadmap-5e"))]
#[test]
fn feature_off_rejects_source_edits_without_changing_saved_or_staged_settings() {
    let mut s = state();
    let before = s.staged.clone();
    for edit in ObservationSwitch::ALL {
        assert!(
            stage_closed(&mut s, edit)
                .unwrap_err()
                .contains("requires roadmap-5e")
        );
        assert_eq!(s.staged, before);
    }
}
#[cfg(feature = "roadmap-5e")]
#[test]
fn native_full_apply_deduplicates_and_restores_all_flags_without_implicit_capture() {
    struct Owned(std::path::PathBuf);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = std::env::temp_dir().join(format!(
        "v2-source-settings-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    std::fs::create_dir(&root).unwrap();
    let owned = Owned(root);
    let mut s = state();
    s.repository = FileSettingsRepository::new(owned.0.join("settings.snapshot"));
    crate::online_settings::stage_memory_only(&mut s.staged);
    let projection = crate::operator_projection::OperatorProjection::start();
    let apply = |s: &mut RuntimeState| {
        let (accepted, previous) = crate::operator_commands::prepare_apply(s)
            .unwrap()
            .persist()
            .unwrap();
        crate::operator_commands::commit_apply(s, accepted.clone(), previous, &projection);
        accepted
    };
    let initial = apply(&mut s);
    for token in TOKENS {
        crate::operator_commands::execute(
            &mut s,
            crate::decode_command(token).unwrap(),
            &projection,
        )
        .unwrap();
        assert!(Arc::ptr_eq(
            &initial,
            s.runtime.applied_settings_snapshot().unwrap()
        ));
    }
    assert_eq!(flags(&s.staged.observation_policy), [true; 7]);
    assert_eq!(s.staged.pair(), initial.candidate().pair());
    assert_eq!(s.staged.dataset_policy, initial.candidate().dataset_policy);
    assert_eq!(
        s.staged.observation_policy.companion_recording_enabled,
        initial
            .candidate()
            .observation_policy
            .companion_recording_enabled
    );
    let before_apply = project(&s, 1).unwrap();
    assert_eq!(before_apply.applied_enabled, Some([false; 7]));
    let accepted = apply(&mut s);
    assert_ne!(initial.fingerprint(), accepted.fingerprint());
    assert!(Arc::ptr_eq(
        &accepted,
        &s.settings.accepted_snapshot().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &accepted,
        s.runtime.applied_settings_snapshot().unwrap()
    ));
    assert_eq!(project(&s, 2).unwrap().applied_enabled, Some([true; 7]));
    let bytes = std::fs::read(owned.0.join("settings.snapshot")).unwrap();
    let same = apply(&mut s);
    assert!(Arc::ptr_eq(&same, &accepted));
    assert_eq!(
        std::fs::read(owned.0.join("settings.snapshot")).unwrap(),
        bytes
    );
    let restored = s.repository.load_latest().unwrap().unwrap();
    assert_eq!(restored.candidate(), accepted.candidate());
    assert!(!s.staged.dataset_policy.enabled);
    assert!(!s.staged.observation_policy.companion_recording_enabled);
    crate::operator_commands::execute(&mut s, OperatorCommand::Open, &projection).unwrap();
    assert!(crate::operator_commands::prepare_apply(&s).is_err());
    assert!(!s.market_enabled);
    drop(projection);
}
