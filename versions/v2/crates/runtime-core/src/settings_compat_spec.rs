use crate::{ObservationPolicy, SettingsCandidate, SettingsError, SettingsPort, SettingsSnapshot};

const V6_MINIMAL_FINGERPRINT: u64 = 2_219_898_347_096_579_939;
const V6_MINIMAL_RESTORED: &str = "V2|6|1|2219898347096579939|1700000000000000|fixture|restored|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64";
const V6_MINIMAL_CANDIDATE_FIELDS: &str = "BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64";
const V7_CANONICAL_CANDIDATE: &str = "settings-v7|fnv1a64-v1|context-policy-v1|BTCUSDT|0|0|0|10000|0|1|10000|1|600000000|0.01|0.25|5|5|10|0|0|0,1|5|3000000|1|0|0|8|250000|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|1|0|0|0|0|0|0|0|0|0|1|8192|512|128|128|32|64|65536";

#[test]
fn v6_minimal_settings_bytes_and_fingerprint_are_frozen() {
    let settings = SettingsPort::new();
    let snapshot = settings
        .apply_with_metadata(
            SettingsCandidate::minimal("BTCUSDT"),
            "fixture",
            "v6-freeze",
        )
        .expect("valid V6 fixture");
    let serialized = snapshot.serialize();
    let fields = serialized.split('|').collect::<Vec<_>>();

    assert_eq!(snapshot.fingerprint(), V6_MINIMAL_FINGERPRINT);
    assert_eq!(fields.len(), 42);
    assert_eq!(fields[0], "V2");
    assert_eq!(fields[1], "6");
    assert_eq!(fields[2], "1");
    assert_eq!(fields[3], V6_MINIMAL_FINGERPRINT.to_string());
    assert_eq!(fields[5], "fixture");
    assert_eq!(fields[6], "v6-freeze");
    assert_eq!(fields[7..].join("|"), V6_MINIMAL_CANDIDATE_FIELDS);
}

#[test]
fn v6_golden_record_restores_and_round_trips_exact_bytes() {
    let restored = SettingsSnapshot::deserialize(V6_MINIMAL_RESTORED)
        .expect("frozen V6 record remains readable");

    assert_eq!(restored.schema_version(), 6);
    assert_eq!(restored.revision(), 1);
    assert_eq!(restored.fingerprint(), V6_MINIMAL_FINGERPRINT);
    assert_eq!(
        restored.candidate().observation_policy,
        ObservationPolicy::disabled()
    );
    assert_eq!(restored.serialize(), V6_MINIMAL_RESTORED);
}

#[test]
fn non_default_policy_uses_canonical_v7_identity_and_round_trips() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.operator_appendix_enabled = true;
    let snapshot = settings
        .apply_with_metadata(candidate, "fixture", "restored")
        .expect("valid V7 fixture");
    let serialized = snapshot.serialize();
    let fields = serialized.split('|').collect::<Vec<_>>();

    assert_eq!(snapshot.schema_version(), 7);
    assert_eq!(fields.len(), 61);
    assert_eq!(fields[1], "7");
    assert_eq!(fields[42], "fnv1a64-v1");
    assert_eq!(
        fields[43..].join("|"),
        "1|0|0|0|0|0|0|0|0|0|1|8192|512|128|128|32|64|65536"
    );
    assert_eq!(snapshot.fingerprint(), 18_312_478_515_918_911_373);
    assert_eq!(
        crate::settings::fingerprint::canonical_v7_bytes(snapshot.candidate()),
        V7_CANONICAL_CANDIDATE
    );

    let restored = SettingsSnapshot::deserialize(&serialized).expect("restore V7 fixture");
    assert_eq!(restored.serialize(), serialized);
    assert_eq!(restored.candidate(), snapshot.candidate());
}

#[test]
fn v7_rejects_unknown_hash_algorithm_and_disabled_policy_reverts_to_v6() {
    let settings = SettingsPort::new();
    let mut enabled = SettingsCandidate::minimal("BTCUSDT");
    enabled.observation_policy.current_open_interest_bridge = true;
    let enabled = settings.apply(enabled).expect("enabled policy");
    let corrupt = enabled.serialize().replacen("fnv1a64-v1", "unknown-v1", 1);
    assert_eq!(
        SettingsSnapshot::deserialize(&corrupt),
        Err(SettingsError::UnsupportedSchema)
    );

    let reverted = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("disabled policy");
    assert_eq!(reverted.schema_version(), 6);
    assert_eq!(reverted.fingerprint(), V6_MINIMAL_FINGERPRINT);
    assert_eq!(reverted.serialize().split('|').count(), 42);
}

#[test]
fn observation_policy_cannot_configure_an_unencodable_operator_appendix() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.max_operator_appendix_bytes = 65_537;

    assert_eq!(settings.apply(candidate), Err(SettingsError::InvalidValues));
}

#[test]
fn slice_c_sampler_policy_uses_v8_while_v7_restores_compatibility_defaults() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    candidate.observation_policy.provider_basis_poll_us = 30_000_000;
    let snapshot = settings
        .apply_with_metadata(candidate, "fixture", "restored")
        .expect("valid V8 fixture");
    let serialized = snapshot.serialize();
    let fields = serialized.split('|').collect::<Vec<_>>();

    assert_eq!(snapshot.schema_version(), 8);
    assert_eq!(fields.len(), 67);
    assert_eq!(
        &fields[61..],
        &["0", "1", "300000000", "900000000", "30000000", "600000000"]
    );
    let restored = SettingsSnapshot::deserialize(&serialized).expect("restore V8 fixture");
    assert_eq!(restored.serialize(), serialized);
    assert_eq!(restored.candidate(), snapshot.candidate());

    let mut legacy_v7 = SettingsCandidate::minimal("BTCUSDT");
    legacy_v7.observation_policy.executed_trade_bridge = true;
    let legacy_v7 = SettingsPort::new().apply(legacy_v7).expect("V7");
    let restored_v7 = SettingsSnapshot::deserialize(&legacy_v7.serialize()).expect("restore V7");
    assert!(
        !restored_v7
            .candidate()
            .observation_policy
            .funding_policy_sampler_enabled
    );
    assert!(
        !restored_v7
            .candidate()
            .observation_policy
            .provider_basis_sampler_enabled
    );
    assert_eq!(
        restored_v7
            .candidate()
            .observation_policy
            .funding_policy_poll_us,
        300_000_000
    );
    assert_eq!(
        restored_v7
            .candidate()
            .observation_policy
            .provider_basis_stale_after_us,
        600_000_000
    );
}
