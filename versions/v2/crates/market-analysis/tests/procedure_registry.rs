use v2_market_analysis::*;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
#[test]
fn an_existing_registry_cannot_create_an_admitted_lease_without_a_real_qualification() {
    let registry = ModelRegistry::new();
    let s = settings();
    registry.reset(s.clone()).unwrap();
    assert!(registry.qualified_lease(&s, 10_000_000_000).is_none());
    assert!(registry.lease(&s, 10_000_000_000).is_none());
}
