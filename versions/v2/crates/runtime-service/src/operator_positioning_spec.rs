use super::*;
use v2_runtime_core::GlobalAccountPolicyEdit;
use v2_runtime_core::{
    FileSettingsRepository, GlobalAccountRuntimePolicy as Policy, ObservationPolicy,
    SessionRuntime, SettingsCandidate, SettingsPort,
};
fn state() -> RuntimeState {
    let settings = SettingsPort::new();
    RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 2),
        settings,
        staged: SettingsCandidate::minimal("BTCUSDT"),
        repository: FileSettingsRepository::new("unused-policy-test.snapshot"),
        status: "test".into(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    }
}
#[test]
fn closed_toggle_changes_only_selected_flag_without_activating_source() {
    let mut s = state();
    let before = s.staged.clone();
    stage_closed(&mut s, GlobalAccountPolicyEdit::Toggle).unwrap();
    let mut expected = before;
    expected.observation_policy.global_account_ratio_sampler = true;
    assert_eq!(s.staged, expected);
    assert!(s.runtime.applied_settings_snapshot().is_none());
    assert!(!s.market_enabled);
    let view = project(&s, 42).unwrap();
    assert!(view.staged_enabled);
    assert_eq!(view.runtime_policy, Policy::Unapplied);
    assert_eq!(view.assessed_at_us, 42);
}
#[test]
fn poll_and_age_cycle_finitely_with_provider_period_floor() {
    let mut s = state();
    stage_closed(&mut s, GlobalAccountPolicyEdit::CyclePoll).unwrap();
    assert_eq!(
        s.staged.observation_policy.global_account_ratio_poll_us,
        600_000_000
    );
    assert_eq!(
        s.staged
            .observation_policy
            .global_account_ratio_stale_after_us,
        900_000_000
    );
    stage_closed(&mut s, GlobalAccountPolicyEdit::CycleMaxAge).unwrap();
    assert_eq!(
        s.staged
            .observation_policy
            .global_account_ratio_stale_after_us,
        1_800_000_000
    );
    s.staged.observation_policy.global_account_ratio_poll_us = 86_400_000_000;
    s.staged
        .observation_policy
        .global_account_ratio_stale_after_us = 86_700_000_000;
    stage_closed(&mut s, GlobalAccountPolicyEdit::CycleMaxAge).unwrap();
    assert_eq!(
        s.staged
            .observation_policy
            .global_account_ratio_stale_after_us,
        86_700_000_000
    );
}
#[test]
fn overflow_rejects_without_partial_candidate_mutation() {
    let mut s = state();
    s.staged.observation_policy.global_account_ratio_poll_us = u64::MAX;
    let before = s.staged.clone();
    assert!(stage_closed(&mut s, GlobalAccountPolicyEdit::CycleMaxAge).is_err());
    assert_eq!(s.staged, before);
}
#[test]
fn open_session_rejects_every_edit_and_preserves_the_shared_applied_arc() {
    let mut s = state();
    let accepted = s.settings.apply(s.staged.clone()).unwrap();
    s.runtime.apply_settings_snapshot(accepted.clone());
    s.settings.open_session().unwrap();
    let before = s.staged.clone();
    for edit in [
        GlobalAccountPolicyEdit::Toggle,
        GlobalAccountPolicyEdit::CyclePoll,
        GlobalAccountPolicyEdit::CycleMaxAge,
    ] {
        assert!(stage_closed(&mut s, edit).unwrap_err().contains("locked"));
        assert_eq!(s.staged, before);
        assert!(std::sync::Arc::ptr_eq(
            &accepted,
            s.runtime.applied_settings_snapshot().unwrap()
        ));
    }
}
#[test]
fn applied_view_uses_actual_schema_identity_and_full_runtime_snapshot() {
    let mut s = state();
    s.staged.observation_policy.global_account_ratio_sampler = true;
    let accepted = s.settings.apply(s.staged.clone()).unwrap();
    s.runtime.apply_settings_snapshot(accepted.clone());
    stage_closed(&mut s, GlobalAccountPolicyEdit::Toggle).unwrap();
    let view = project(&s, 55).unwrap();
    assert!(!view.staged_enabled);
    assert_eq!(view.applied_enabled, Some(true));
    assert_eq!(view.applied_revision, Some(accepted.revision()));
    assert_eq!(view.applied_fingerprint, Some(accepted.fingerprint()));
    assert_eq!(view.runtime_policy, Policy::Current);
    assert_eq!(view.period_us, ObservationPolicy::POSITIONING_PERIOD_US);
    assert_eq!(view.runtime_supported, cfg!(feature = "roadmap-5e"));
}
#[test]
fn legacy_view_keeps_timings_absent_and_busy_reader_is_explicit() {
    let mut s = state();
    let accepted = s.settings.apply(s.staged.clone()).unwrap();
    assert!(accepted.schema_version() < 9);
    s.runtime.apply_settings_snapshot(accepted);
    let view = project(&s, 66).unwrap();
    assert_eq!(view.applied_poll_us, None);
    assert_eq!(view.applied_max_age_us, None);
    assert_eq!(view.runtime_policy, Policy::Disabled);
    let lock = Mutex::new(s);
    let guard = lock.lock().unwrap();
    assert!(query(&lock).unwrap_err().contains("delayed"));
    drop(guard);
    let parsed = v2_runtime_core::decode_global_account_policy(&query(&lock).unwrap()).unwrap();
    assert_eq!(parsed.applied_schema_version, view.applied_schema_version);
}

mod native {
    use super::*;
    use v2_runtime_core::{OperatorCommand, SettingsRepository};
    struct Owned(std::path::PathBuf);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn production_apply_roundtrip_is_full_arc_deduplicated_and_closed_only() {
        let root = std::env::temp_dir().join(format!(
            "v2-ps-apply-{}-{}",
            std::process::id(),
            crate::now_us()
        ));
        std::fs::create_dir(&root).unwrap();
        let owned = Owned(root);
        let mut s = state();
        s.repository = FileSettingsRepository::new(owned.0.join("settings.snapshot"));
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
        let mut expected = s.staged.clone();
        expected.observation_policy.global_account_ratio_sampler = true;
        let cmd = crate::decode_command("GLOBAL_ACCOUNT_TOGGLE").unwrap();
        assert_eq!(
            cmd,
            OperatorCommand::EditGlobalAccountPolicy(GlobalAccountPolicyEdit::Toggle)
        );
        crate::operator_commands::execute(&mut s, cmd, &projection).unwrap();
        assert_eq!(s.staged, expected);
        assert!(std::sync::Arc::ptr_eq(
            &initial,
            s.runtime.applied_settings_snapshot().unwrap()
        ));
        let applied = apply(&mut s);
        assert_eq!(applied.schema_version(), 9);
        assert!(std::sync::Arc::ptr_eq(
            &applied,
            s.runtime.applied_settings_snapshot().unwrap()
        ));
        assert!(std::sync::Arc::ptr_eq(
            &applied,
            &s.settings.accepted_snapshot().unwrap()
        ));
        let bytes = std::fs::read(owned.0.join("settings.snapshot")).unwrap();
        let same = apply(&mut s);
        assert_eq!(
            (same.revision(), same.fingerprint()),
            (applied.revision(), applied.fingerprint())
        );
        assert_eq!(
            std::fs::read(owned.0.join("settings.snapshot")).unwrap(),
            bytes
        );
        let restored = s.repository.load_latest().unwrap().unwrap();
        assert_eq!(restored.candidate(), &expected);
        crate::operator_commands::execute(&mut s, OperatorCommand::Open, &projection).unwrap();
        assert!(crate::operator_commands::execute(&mut s, cmd, &projection).is_err());
        assert_eq!(s.staged, expected);
        assert!(crate::operator_commands::prepare_apply(&s).is_err());
        assert!(!s.market_enabled);
        drop(projection);
    }
}
