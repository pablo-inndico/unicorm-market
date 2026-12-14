use super::*;
use std::sync::RwLock;
fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    v2_runtime_core::SettingsPort::new()
        .restore(&v2_runtime_core::FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
fn authority(s: v2_runtime_core::SharedSettingsSnapshot) -> CurrentAuthority {
    CurrentAuthority {
        source: v2_runtime_core::MarketRuntime::from_settings(Some(s.clone())).source_state(),
        settings: s,
        fence: None,
        enabled: true,
        assessed_at_us: 100,
    }
}
#[test]
fn live_capture_busy_cache_returns_without_waiting_or_calling_the_clock() {
    let cache = Mutex::new(LaneCache::default());
    let guard = cache.lock().unwrap();
    let reader = NativeReader::new(Arc::new(RwLock::new(
        v2_runtime_core::EvidenceSnapshot::unavailable(),
    )));
    let result = capture_native(&cache, &authority(settings()), &reader, || {
        panic!("clock must follow successful guard release")
    });
    assert!(matches!(result, Err(InputReason::Capacity)));
    drop(guard);
}
#[test]
fn live_capture_rejects_a_reconstructed_equal_settings_object() {
    let a = authority(settings());
    let mut c = LaneCache::default();
    let other = settings();
    assert_eq!(other.fingerprint(), a.settings.fingerprint());
    assert!(!Arc::ptr_eq(&other, &a.settings));
    c.settings = Some(other);
    let reader = NativeReader::new(Arc::new(RwLock::new(
        v2_runtime_core::EvidenceSnapshot::unavailable(),
    )));
    assert!(matches!(
        capture_native(&Mutex::new(c), &a, &reader, || 100),
        Err(InputReason::ForeignSettings)
    ));
}
