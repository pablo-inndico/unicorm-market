//! Actual public file loader and production Apply transaction; no exchange/socket.
use super::*;
use crate::{
    RuntimeState,
    operator_commands::{commit_apply, execute, prepare_apply},
    operator_projection::OperatorProjection,
};
use v2_runtime_core::{OperatorCommand, SessionRuntime};
#[test]
fn old_file_bootstrap_has_no_source_io_until_closed_apply_commits_the_new_arc() {
    for literal in [V7, V8] {
        let fixture = FileFixture::new(literal);
        let settings = SettingsPort::new();
        let staged = crate::online_settings::bootstrap(&settings, &fixture.repository);
        let old = settings.accepted_snapshot().unwrap();
        let mut state = RuntimeState {
            runtime: SessionRuntime::new(settings.clone(), 8),
            settings,
            staged,
            repository: fixture.repository.clone(),
            status: "legacy fixture".into(),
            market_status: None,
            futures_market_status: None,
            spot_status: None,
            open_interest_status: None,
            market_enabled: true,
        };
        assert!(old.schema_version() < 9);
        assert_eq!(fixture.bytes(), literal.as_bytes());
        assert_eq!(state.staged, *old.candidate());
        assert!(Arc::ptr_eq(
            &old,
            state.runtime.applied_settings_snapshot().unwrap()
        ));
        let (mut controller, factory, authority, mut receiver) = legacy_controller(&old);
        assert_upgrade_only(&mut controller, &factory, &old, &mut receiver);
        let projection = OperatorProjection::start();
        execute(&mut state, OperatorCommand::Open, &projection).unwrap();
        assert!(prepare_apply(&state).is_err());
        assert_eq!(fixture.bytes(), literal.as_bytes());
        assert!(Arc::ptr_eq(
            &old,
            state.runtime.applied_settings_snapshot().unwrap()
        ));
        execute(&mut state, OperatorCommand::Close, &projection).unwrap();
        let (accepted, previous) = prepare_apply(&state).unwrap().persist().unwrap();
        assert_eq!(accepted.schema_version(), 9);
        assert_eq!(accepted.candidate(), old.candidate());
        assert!(Arc::ptr_eq(
            &old,
            state.runtime.applied_settings_snapshot().unwrap()
        ));
        assert_eq!(factory.counters(), (0, 0, 0));
        commit_apply(&mut state, accepted.clone(), previous, &projection);
        assert!(Arc::ptr_eq(
            &accepted,
            state.runtime.applied_settings_snapshot().unwrap()
        ));
        assert!(Arc::ptr_eq(
            &accepted,
            &state.settings.accepted_snapshot().unwrap()
        ));
        let stored = fixture.repository.load_latest().unwrap().unwrap();
        assert_eq!(
            (stored.revision(), stored.fingerprint()),
            (accepted.revision(), accepted.fingerprint())
        );
        assert_eq!(stored.candidate(), accepted.candidate());
        let bytes = fixture.bytes();
        assert_ne!(bytes, literal.as_bytes());
        let (same, previous) = prepare_apply(&state).unwrap().persist().unwrap();
        assert!(Arc::ptr_eq(&same, &accepted));
        commit_apply(&mut state, same, previous, &projection);
        assert_eq!(fixture.bytes(), bytes);
        assert_new_source(&mut controller, &factory, &authority, &accepted);
        drop(projection);
    }
}
