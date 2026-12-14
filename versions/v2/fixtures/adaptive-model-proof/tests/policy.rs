use std::sync::Arc;
use v2_runtime_core::*;

#[test]
fn disabled_adaptation_preserves_the_literal_legacy_identity() {
    let candidate = SettingsCandidate::minimal("BTCUSDT");
    assert_eq!(candidate.adaptive_model, AdaptiveModelPolicy::default());
    assert!(!candidate.adaptive_model.enabled);
    let s = SettingsPort::new().apply(candidate).unwrap();
    assert_eq!(s.schema_version(), 6);
    assert_eq!(s.fingerprint(), 2_219_898_347_096_579_939);
}

#[test]
fn adaptive_policy_roundtrips_full_settings_and_reapplication_is_the_same_arc() {
    let path = std::env::temp_dir().join(format!("unicorm-adaptive-policy-{}", std::process::id()));
    let repo = FileSettingsRepository::new(path.clone());
    let p = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    c.adaptive_model.enabled = true;
    let a = p.apply_persisted(c.clone(), &repo).unwrap();
    assert_eq!(a.schema_version(), 11);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap().split('|').count(),
        84
    );
    let same = p.apply_persisted(c.clone(), &repo).unwrap();
    assert!(Arc::ptr_eq(&a, &same));
    let restored = SettingsPort::new().restore(&repo).unwrap().unwrap();
    assert_eq!(restored.candidate(), &c);
    assert_eq!(restored.fingerprint(), a.fingerprint());
    assert!(restored.requested_allocation_bytes().unwrap() > 0);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn adaptive_fields_change_identity_but_never_unlock_open_settings() {
    let p = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.adaptive_model.enabled = true;
    let first = p.apply(c.clone()).unwrap();
    c.adaptive_model.update_interval_us += 1;
    let second = p.apply(c.clone()).unwrap();
    assert_ne!(first.fingerprint(), second.fingerprint());
    assert!(Arc::ptr_eq(&p.open_session().unwrap(), &second));
    c.adaptive_model.enabled = false;
    assert_eq!(p.apply(c).unwrap_err(), SettingsError::SessionOpen);
    assert!(Arc::ptr_eq(&p.loaded_snapshot().unwrap(), &second));
}

#[test]
fn adaptive_policy_refuses_invalid_canonical_bounds() {
    for field in 0..4 {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        match field {
            0 => c.adaptive_model.update_interval_us = 0,
            1 => c.adaptive_model.retention_us = 0,
            2 => c.adaptive_model.minimum_pairs = 0,
            _ => c.adaptive_model.minimum_pairs = 4097,
        }
        assert!(SettingsPort::new().apply(c).is_err());
    }
}
