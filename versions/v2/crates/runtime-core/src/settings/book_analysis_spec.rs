use super::positioning_fixtures as fixtures;
use super::*;

#[test]
fn default_book_policy_preserves_legacy_identity_and_is_disabled() {
    let port = SettingsPort::new();
    let s = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    assert!(!s.candidate().book_analysis.enabled);
    assert_eq!(s.schema_version(), 6);
    assert_eq!(s.fingerprint(), 2_219_898_347_096_579_939);
    assert_eq!(
        s.candidate().book_analysis.band_edges_bps,
        [5., 10., 25., 50., 100.]
    );
}

#[test]
fn book_policy_rejects_bad_edges_even_when_disabled() {
    for edges in [
        vec![],
        vec![0.],
        vec![2., 2.],
        vec![2., 1.],
        vec![f64::NAN],
        vec![1.; 9],
    ] {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.book_analysis.band_edges_bps = edges;
        assert_eq!(c.validate(), Err(SettingsError::InvalidValues));
    }
}

#[test]
fn cadence_capacity_and_ratios_are_checked_before_apply() {
    for cadence in [0, 1, u64::MAX] {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.book_analysis.sample_cadence_us = cadence;
        assert_eq!(c.validate(), Err(SettingsError::InvalidValues));
    }
    for value in [0., -0.1, 1.1, f64::NAN, f64::INFINITY] {
        for field in 0..3 {
            let mut c = SettingsCandidate::minimal("BTCUSDT");
            match field {
                0 => c.book_analysis.concentration_min_share = value,
                1 => c.book_analysis.depletion_trigger_fraction = value,
                _ => c.book_analysis.recovery_fraction = value,
            }
            assert_eq!(c.validate(), Err(SettingsError::InvalidValues));
        }
    }
    for coverage in [0, 10001] {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.book_analysis.persistence_min_coverage_bps = coverage;
        assert_eq!(c.validate(), Err(SettingsError::InvalidValues));
    }
}

#[test]
fn every_book_field_round_trips_hashes_and_rejects_tampering() {
    let mut hashes = std::collections::HashSet::new();
    for field in 0..7 {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        match field {
            0 => c.book_analysis.enabled = true,
            1 => c.book_analysis.band_edges_bps = vec![1., 5.],
            2 => c.book_analysis.sample_cadence_us += 1,
            3 => c.book_analysis.concentration_min_share = 0.3,
            4 => c.book_analysis.persistence_min_coverage_bps = 9001,
            5 => c.book_analysis.depletion_trigger_fraction = 0.3,
            _ => c.book_analysis.recovery_fraction = 0.8,
        }
        let s = SettingsPort::new().apply(c.clone()).unwrap();
        assert_eq!(s.schema_version(), 10);
        assert!(hashes.insert(s.fingerprint()));
        let bytes = s.serialize();
        assert_eq!(bytes.split('|').count(), 80);
        assert_eq!(
            SettingsSnapshot::deserialize(&bytes).unwrap().candidate(),
            &c
        );
        let mut fields = bytes.split('|').collect::<Vec<_>>();
        fields[79] = "0.123";
        assert!(SettingsSnapshot::deserialize(&fields.join("|")).is_err());
    }
}

#[test]
fn legacy_v6_to_v9_bytes_remain_identical_with_book_disabled() {
    for record in [fixtures::V6, fixtures::V7, fixtures::V8, fixtures::V9] {
        let s = SettingsSnapshot::deserialize(record).unwrap();
        assert!(!s.candidate().book_analysis.enabled);
        assert_eq!(s.serialize(), record);
    }
    let migrated = SettingsSnapshot::deserialize(fixtures::V5).unwrap();
    assert!(!migrated.candidate().book_analysis.enabled);
}

#[test]
fn persisted_policy_saves_once_and_failed_change_keeps_previous_authority() {
    use std::sync::atomic::Ordering;
    let repo = fixtures::Repository::new(fixtures::V9);
    let port = SettingsPort::new();
    let old = port.restore(&repo).unwrap().unwrap();
    let mut c = old.candidate().clone();
    c.book_analysis.enabled = true;
    let new = port.apply_persisted(c.clone(), &repo).unwrap();
    assert!(Arc::ptr_eq(
        &new,
        &port.apply_persisted(c.clone(), &repo).unwrap()
    ));
    assert_eq!(repo.saves.load(Ordering::Acquire), 1);
    let restored = SettingsPort::new().restore(&repo).unwrap().unwrap();
    assert_eq!(*restored, *new);
    assert_eq!(
        restored.candidate().observation_policy,
        old.candidate().observation_policy
    );
    repo.fail.store(true, Ordering::Release);
    c.book_analysis.recovery_fraction = 0.8;
    assert_eq!(
        port.apply_persisted(c, &repo),
        Err(SettingsError::Persistence(FailureCode::PersistenceDegraded))
    );
    assert!(Arc::ptr_eq(&new, &port.accepted_snapshot().unwrap()));
}

#[test]
fn apply_is_closed_only_and_noop_reuses_the_full_arc() {
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    let s = port.apply(c.clone()).unwrap();
    assert!(Arc::ptr_eq(&s, &port.apply(c.clone()).unwrap()));
    assert!(Arc::ptr_eq(&s, &port.open_session().unwrap()));
    c.book_analysis.recovery_fraction = 0.8;
    assert_eq!(port.apply(c), Err(SettingsError::SessionOpen));
    assert!(Arc::ptr_eq(&s, &port.runtime_snapshot().unwrap()));
}
