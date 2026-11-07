//! Fresh online defaults and a complete-candidate recording policy operation.
use v2_runtime_core::{FileSettingsRepository, SettingsCandidate, SettingsPort};

/// Cold bootstrap preserves saved preferences; no runtime/session mutation here.
pub(crate) fn bootstrap(
    settings: &SettingsPort,
    repository: &FileSettingsRepository,
) -> SettingsCandidate {
    match settings.restore(repository) {
        Ok(Some(snapshot)) => snapshot.candidate().clone(),
        _ => {
            let mut candidate = SettingsCandidate::minimal("BTCUSDT");
            stage_memory_only(&mut candidate);
            candidate
        }
    }
}

/// Called only after the operator handler has validated the CLOSED boundary.
pub(crate) fn stage_memory_only(candidate: &mut SettingsCandidate) {
    candidate.dataset_policy.enabled = false;
    candidate.observation_policy.companion_recording_enabled = false;
}

#[cfg(test)]
mod spec {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    fn repository() -> FileSettingsRepository {
        FileSettingsRepository::new(std::env::temp_dir().join(format!(
            "v2-online-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
    #[test]
    fn fresh_bootstrap_disables_recording_without_applying_or_changing_legacy_defaults() {
        let port = SettingsPort::new();
        let candidate = bootstrap(&port, &repository());
        assert!(!candidate.dataset_policy.enabled);
        assert!(!candidate.observation_policy.companion_recording_enabled);
        assert!(port.accepted_snapshot().is_none());
        assert!(SettingsCandidate::minimal("BTCUSDT").dataset_policy.enabled);
    }
    #[test]
    fn memory_candidate_change_is_idempotent_and_preserves_every_other_field() {
        let mut candidate = SettingsCandidate::minimal("ETHUSDT");
        candidate.observation_policy.companion_recording_enabled = true;
        candidate.leverage = 4.0;
        let mut expected = candidate.clone();
        expected.dataset_policy.enabled = false;
        expected.observation_policy.companion_recording_enabled = false;
        stage_memory_only(&mut candidate);
        assert_eq!(candidate, expected);
        stage_memory_only(&mut candidate);
        assert_eq!(candidate, expected);
    }
    #[test]
    fn saved_recording_preferences_restore_exactly_including_mixed_flags() {
        for (base, companion) in [(false, false), (false, true), (true, false), (true, true)] {
            let repo = repository();
            let mut candidate = SettingsCandidate::minimal("BTCUSDT");
            candidate.dataset_policy.enabled = base;
            candidate.observation_policy.companion_recording_enabled = companion;
            let saved = SettingsPort::new()
                .apply_persisted(candidate.clone(), &repo)
                .unwrap();
            let port = SettingsPort::new();
            assert_eq!(bootstrap(&port, &repo), candidate);
            let restored = port.accepted_snapshot().unwrap();
            assert_eq!(restored.revision(), saved.revision());
            assert_eq!(restored.fingerprint(), saved.fingerprint());
            assert_eq!(restored.candidate(), saved.candidate());
            // Applying the restored unchanged candidate must retain its identity.
            let unchanged = port.apply_persisted(candidate, &repo).unwrap();
            assert_eq!(unchanged.revision(), restored.revision());
        }
    }
}
