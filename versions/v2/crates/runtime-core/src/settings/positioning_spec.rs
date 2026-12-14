use super::*;
use std::sync::atomic::Ordering;

use crate::settings::positioning_fixtures as fixtures;
use fixtures::*;

#[test]
fn canonical_defaults_and_boundary_policy_are_valid_without_enabling_sources() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    assert_eq!(
        values(&c.observation_policy),
        [
            300_000_000,
            600_000_000,
            300_000_000,
            600_000_000,
            300_000_000,
            600_000_000
        ]
    );
    assert!(c.validate().is_ok());
    for pair in 0..3 {
        set(&mut c.observation_policy, pair * 2, 86_400_000_000);
        set(&mut c.observation_policy, pair * 2 + 1, 86_700_000_000);
    }
    assert!(c.validate().is_ok());
    assert_eq!(SettingsPort::new().apply(c).unwrap().schema_version(), 9);
}

#[test]
fn invalid_timing_is_rejected_for_each_family_even_when_disabled() {
    for pair in 0..3 {
        for (poll, stale) in [
            (0, 600_000_000),
            (299_999_999, 600_000_000),
            (86_400_000_001, u64::MAX),
            (u64::MAX, u64::MAX),
            (300_000_000, 599_999_999),
        ] {
            let mut c = SettingsCandidate::minimal("BTCUSDT");
            set(&mut c.observation_policy, pair * 2, poll);
            set(&mut c.observation_policy, pair * 2 + 1, stale);
            assert_eq!(
                c.validate(),
                Err(SettingsError::InvalidValues),
                "family{pair} poll{poll} stale{stale}"
            );
        }
    }
}

#[test]
fn each_positioning_enable_selects_v9_and_default_disable_returns_frozen_v6() {
    for family in 0..3 {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        match family {
            0 => c.observation_policy.global_account_ratio_sampler = true,
            1 => c.observation_policy.top_trader_account_ratio_sampler = true,
            _ => c.observation_policy.top_trader_position_ratio_sampler = true,
        }
        assert_eq!(port.apply(c).unwrap().schema_version(), 9);
        let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
        assert_eq!(
            (disabled.schema_version(), disabled.fingerprint()),
            (6, 2_219_898_347_096_579_939)
        );
    }
}

#[test]
fn all_six_timing_fields_are_encoded_hashed_and_round_trip_independently() {
    let base = SettingsSnapshot::deserialize(V8)
        .unwrap()
        .candidate()
        .clone();
    let baseline = SettingsPort::new().apply(base.clone()).unwrap();
    let mut hashes = std::collections::HashSet::new();
    for index in 0..6 {
        let mut c = base.clone();
        if index % 2 == 0 {
            set(&mut c.observation_policy, index + 1, 600_000_001);
        }
        let old = values(&c.observation_policy)[index];
        set(&mut c.observation_policy, index, old + 1);
        let s = SettingsPort::new().apply(c.clone()).unwrap();
        assert_eq!(s.schema_version(), 9);
        assert_ne!(s.fingerprint(), baseline.fingerprint());
        assert!(hashes.insert(s.fingerprint()));
        let bytes = s.serialize();
        assert_eq!(bytes.split('|').count(), 73);
        assert_eq!(
            SettingsSnapshot::deserialize(&bytes).unwrap().candidate(),
            &c
        );
    }
}

#[test]
fn literal_v9_identity_keeps_nondefault_slice_c_values_and_metadata() {
    let legacy = SettingsSnapshot::deserialize(V8).unwrap();
    let applied = SettingsPort::new()
        .apply(legacy.candidate().clone())
        .unwrap();
    assert_eq!(applied.fingerprint(), 5_834_864_973_800_902_247);
    let literal = SettingsSnapshot::deserialize(V9).unwrap();
    assert_eq!(literal.serialize(), V9);
    assert_eq!(literal.candidate(), applied.candidate());
    assert!(
        literal
            .candidate()
            .observation_policy
            .provider_basis_sampler_enabled
    );
    assert_eq!(
        literal
            .candidate()
            .observation_policy
            .provider_basis_poll_us,
        30_000_000
    );
}

#[test]
fn literal_legacy_records_preserve_schema_hash_metadata_and_compatibility_defaults() {
    for (record, schema) in [(V6, 6), (V7, 7), (V8, 8)] {
        let s = SettingsSnapshot::deserialize(record).unwrap();
        assert_eq!(s.schema_version(), schema);
        assert_eq!(s.serialize(), record);
        assert_eq!(
            values(&s.candidate().observation_policy),
            [
                300_000_000,
                600_000_000,
                300_000_000,
                600_000_000,
                300_000_000,
                600_000_000
            ]
        );
    }
}

#[test]
fn explicit_closed_apply_migrates_equal_legacy_candidate_once_in_memory_and_storage() {
    for record in [V7, V8] {
        for persisted in [false, true] {
            let repo = Repository::new(record);
            let port = SettingsPort::new();
            let old = port.restore(&repo).unwrap().unwrap();
            let candidate = old.candidate().clone();
            let apply = || {
                if persisted {
                    port.apply_persisted(candidate.clone(), &repo)
                } else {
                    port.apply(candidate.clone())
                }
            };
            let new = apply().unwrap();
            assert_eq!(new.schema_version(), 9);
            assert_eq!(new.revision(), 42);
            assert_ne!(old.fingerprint(), new.fingerprint());
            assert!(!Arc::ptr_eq(&old, &new));
            assert_eq!(new.candidate(), old.candidate());
            assert!(Arc::ptr_eq(&new, &apply().unwrap()));
            assert_eq!(repo.saves.load(Ordering::Acquire), usize::from(persisted));
        }
    }
}

#[test]
fn open_session_refuses_migration_and_keeps_the_same_loaded_complete_arc() {
    let repo = Repository::new(V8);
    let port = SettingsPort::new();
    let old = port.restore(&repo).unwrap().unwrap();
    let loaded = port.open_session().unwrap();
    assert!(Arc::ptr_eq(&old, &loaded));
    assert_eq!(
        port.apply(old.candidate().clone()),
        Err(SettingsError::SessionOpen)
    );
    assert_eq!(
        port.apply_persisted(old.candidate().clone(), &repo),
        Err(SettingsError::SessionOpen)
    );
    assert!(Arc::ptr_eq(&old, &port.runtime_snapshot().unwrap()));
    assert_eq!(repo.saves.load(Ordering::Acquire), 0);
}

#[test]
fn failed_v9_save_preserves_previous_authority_and_record() {
    let repo = Repository::new(V8);
    let port = SettingsPort::new();
    let old = port.restore(&repo).unwrap().unwrap();
    repo.fail.store(true, Ordering::Release);
    assert_eq!(
        port.apply_persisted(old.candidate().clone(), &repo),
        Err(SettingsError::Persistence(FailureCode::PersistenceDegraded))
    );
    assert!(Arc::ptr_eq(&old, &port.accepted_snapshot().unwrap()));
    assert_eq!(*repo.record.lock().unwrap(), V8);
}

#[test]
fn migration_reason_text_never_triggers_a_save_for_current_schemas() {
    for record in [V6, V7, V8, V9] {
        let bytes = record.replace("original-reason", LEGACY_MIGRATION_REASON);
        let repo = Repository::new(&bytes);
        let port = SettingsPort::new();
        let s = port.restore(&repo).unwrap().unwrap();
        assert_eq!(s.serialize(), bytes);
        assert_eq!(repo.saves.load(Ordering::Acquire), 0);
        assert!(!s.legacy_migration_pending);
    }
}

#[test]
fn v5_migration_saves_once_and_failure_leaves_old_arc_and_legacy_record_retryable() {
    let repo = Repository::new(V5);
    let port = SettingsPort::new();
    let old = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    repo.fail.store(true, Ordering::Release);
    assert_eq!(
        port.restore(&repo),
        Err(SettingsError::Persistence(FailureCode::PersistenceDegraded))
    );
    assert!(Arc::ptr_eq(&old, &port.accepted_snapshot().unwrap()));
    assert_eq!(*repo.record.lock().unwrap(), V5);
    repo.fail.store(false, Ordering::Release);
    let new = port.restore(&repo).unwrap().unwrap();
    assert_eq!(new.schema_version(), 6);
    assert!(!new.legacy_migration_pending);
    let again = SettingsPort::new().restore(&repo).unwrap().unwrap();
    assert_eq!(repo.saves.load(Ordering::Acquire), 1);
    assert_eq!(*new, *again);
}

#[test]
fn v9_rejects_corrupt_fields_fingerprint_algorithm_and_shape() {
    for (index, value) in [
        (3, "0"),
        (42, "unknown"),
        (67, "invalid"),
        (68, "0"),
        (72, "600000001"),
    ] {
        let mut fields = V9.split('|').collect::<Vec<_>>();
        fields[index] = value;
        assert!(SettingsSnapshot::deserialize(&fields.join("|")).is_err());
    }
    assert!(SettingsSnapshot::deserialize(&format!("{V9}|0")).is_err());
    assert!(SettingsSnapshot::deserialize(V9.rsplit_once('|').unwrap().0).is_err());
}

#[test]
fn private_migration_flag_is_not_wire_or_hash_authority_and_layout_is_charged() {
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut copy = (*s).clone();
    copy.legacy_migration_pending = true;
    assert_eq!(copy.serialize(), s.serialize());
    assert_eq!(copy.fingerprint(), s.fingerprint());
    assert_eq!(
        copy.requested_allocation_bytes(),
        s.requested_allocation_bytes()
    );
    eprintln!(
        "POSITIONING_LAYOUT policy={} snapshot={} requested={}",
        std::mem::size_of::<ObservationPolicy>(),
        std::mem::size_of::<SettingsSnapshot>(),
        s.requested_allocation_bytes().unwrap()
    );
}
