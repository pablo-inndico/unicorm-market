//! Separately versioned legacy fixtures; public loading never upgrades or saves.
use std::path::Path;
use v2_runtime_core::{
    FileSettingsRepository, SettingsPort, SettingsRepository, SharedSettingsSnapshot,
};
const OFF: &str = "V2|8|41|15153840973191529071|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000";
const ON: &str = "V2|8|41|1343756924360943888|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|1|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000";
pub(super) fn load(root: &Path) -> SharedSettingsSnapshot {
    let restore = |name: &str, bytes: &str| {
        let path = root.join(name);
        std::fs::write(&path, bytes).unwrap();
        SettingsPort::new()
            .restore(&FileSettingsRepository::new(path))
            .unwrap()
            .unwrap()
    };
    let original = restore("legacy-off.snapshot", OFF);
    let enabled = restore("legacy-on.snapshot", ON);
    assert_eq!(original.schema_version(), 8);
    assert_eq!(original.revision(), 41);
    assert_eq!(original.fingerprint(), 15153840973191529071);
    assert!(
        !original
            .candidate()
            .observation_policy
            .companion_recording_enabled
    );
    assert_eq!(enabled.schema_version(), 8);
    assert_eq!(enabled.revision(), 41);
    assert_eq!(enabled.fingerprint(), 1343756924360943888);
    let mut expected = original.candidate().clone();
    expected.observation_policy.companion_recording_enabled = true;
    assert_eq!(enabled.candidate(), &expected);
    assert!(enabled.candidate().dataset_policy.enabled);
    assert!(
        enabled
            .candidate()
            .observation_policy
            .global_account_ratio_sampler
    );
    FileSettingsRepository::new(root.join("serialized-off.snapshot"))
        .save(&original)
        .unwrap();
    FileSettingsRepository::new(root.join("serialized-on.snapshot"))
        .save(&enabled)
        .unwrap();
    check(root);
    enabled
}
pub(super) fn check(root: &Path) {
    assert_eq!(
        std::fs::read(root.join("serialized-off.snapshot")).unwrap(),
        OFF.as_bytes()
    );
    assert_eq!(
        std::fs::read(root.join("serialized-on.snapshot")).unwrap(),
        ON.as_bytes()
    );
    assert_eq!(
        std::fs::read(root.join("legacy-off.snapshot")).unwrap(),
        OFF.as_bytes()
    );
    assert_eq!(
        std::fs::read(root.join("legacy-on.snapshot")).unwrap(),
        ON.as_bytes()
    );
}
