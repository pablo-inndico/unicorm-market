use super::*;

fn evidence(sequence: u64) -> (HistoricalOpenInterestDisposition, ObservationLossLineage) {
    settings_mismatch_from_row(&v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 2.5,
        provider_reported_value: 100.0,
        period_end_us: 1_000 + sequence,
        request_started_us: 1_100,
        received_at_us: 1_200 + sequence,
        source_revision: 7,
        source_fingerprint: 99,
        sampler_generation: 3,
        request_sequence: sequence,
    })
    .unwrap()
}

#[test]
fn poisoned_audit_fallback_drains_owned_entries_instead_of_remaining_pending_forever() {
    let (ingress, mut receiver) =
        OpenInterestAuditIngress::bounded(1, CaptureBindingAuthority::default());
    for sequence in [1, 2] {
        let (disposition, lineage) = evidence(sequence);
        assert_eq!(
            ingress.try_publish_settings_mismatch(disposition, lineage),
            IngressOutcome::Accepted
        );
    }
    assert_eq!(receiver.pending(), 2);
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = ingress.telemetry.fallback.lock().unwrap();
        panic!("controlled audit fallback poison");
    }));
    assert!(poisoned.is_err());
    let mut observed = Vec::new();
    for _ in 0..2 {
        if let Some(item) = receiver.try_next() {
            observed.push(item.disposition.unwrap().request_sequence);
        }
    }
    observed.sort_unstable();
    assert_eq!(
        observed,
        vec![1, 2],
        "owned poisoned fallback must remain drainable"
    );
    assert_eq!(receiver.pending(), 0);
    assert_eq!(receiver.dropped(), 0);
}

fn poison(ingress: &OpenInterestAuditIngress) {
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = ingress.telemetry.fallback.lock().unwrap();
            panic!("controlled bound audit poison");
        }))
        .is_err()
    );
}

fn fixture(label: &str) -> (std::path::PathBuf, v2_runtime_core::SharedSettingsSnapshot) {
    let root = std::env::temp_dir().join(format!("v2-audit-poison-{label}-{}", std::process::id()));
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.reference_price_bridge = true;
    (
        root,
        v2_runtime_core::SettingsPort::new()
            .apply(candidate)
            .unwrap(),
    )
}

fn persist(mut item: HistoricalAuditItem) {
    let recorder = item.binding.recorder().unwrap();
    if let Some(disposition) = item.disposition.take() {
        assert_ne!(
            recorder
                .try_record_historical_disposition_accounted(disposition)
                .retention,
            v2_market_dataset::ObservationLossRetention::Unaccounted
        );
    }
    if let Some(lineage) = item.lineage.take() {
        assert_ne!(
            recorder
                .try_record_loss_accounted(
                    v2_market_observation::ObservationFamily::HistoricalOpenInterest,
                    lineage
                )
                .retention,
            v2_market_dataset::ObservationLossRetention::Unaccounted
        );
    }
}

#[test]
fn poisoned_audit_fallback_marks_queued_a_bindings_without_reassigning_them_to_b() {
    use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet, read_observation_family};
    use v2_market_observation::ObservationFamily;
    let (root, settings) = fixture("queued-a");
    let a = BaseCaptureRunId::new("queued-a").unwrap();
    let b = BaseCaptureRunId::new("current-b").unwrap();
    let family = ObservationFamily::HistoricalOpenInterest;
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());
    for sequence in [1, 2] {
        let (disposition, lineage) = evidence(sequence);
        assert_eq!(
            ingress.try_publish_settings_mismatch(disposition, lineage),
            IngressOutcome::Accepted
        );
    }
    poison(&ingress);
    receiver.mark_poisoned_recorder(None); // No current recorder can rescue A.
    for _ in 0..2 {
        let item = receiver.try_next().expect("queued primary and fallback");
        assert_eq!(item.binding.id(), Some(&a));
        persist(item);
    }
    authority.publish(None);
    assert!(
        Arc::try_unwrap(recorder).ok().unwrap().close().is_err(),
        "receiver must invalidate A even though every row was queued before poison"
    );
    let stored_a = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker_a = stored_a.incomplete.unwrap();
    assert_eq!(marker_a.lost_rows_total, 2);
    assert_eq!(marker_a.settings_mismatch_rows, 2);
    assert_eq!(marker_a.lineage_overflow, 0);
    let recorder_b =
        ObservationRecorderSet::start(root.clone(), settings.clone(), b.clone(), 4, 4).unwrap();
    receiver.mark_poisoned_recorder(Some(&recorder_b));
    receiver.mark_poisoned_recorder(Some(&recorder_b));
    assert!(recorder_b.close().is_err());
    let stored_b = read_observation_family(
        &root,
        &b,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker_b = stored_b.incomplete.unwrap();
    assert_eq!(marker_b.lost_rows_total, 0);
    assert_eq!(marker_b.settings_mismatch_rows, 0);
    for capture in [&a, &b] {
        assert!(
            read_observation_family(
                &root,
                capture,
                settings.revision(),
                settings.fingerprint(),
                ObservationFamily::ReferencePrice
            )
            .unwrap()
            .incomplete
            .is_none()
        );
    }
    assert_eq!(receiver.pending(), 0);
    assert_eq!(receiver.accepted(), 2);
    assert_eq!(receiver.dropped(), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn poisoned_audit_fallback_overflow_marks_a_before_retirement_without_queued_a_work() {
    use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet, read_observation_family};
    use v2_market_observation::ObservationFamily;
    let (root, settings) = fixture("overflow-a");
    let a = BaseCaptureRunId::new("overflow-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());
    for sequence in [1, 2] {
        let (disposition, lineage) = evidence(sequence);
        ingress.try_publish_settings_mismatch(disposition, lineage);
    }
    poison(&ingress);
    authority.publish(Some(recorder.clone()));
    let guard = ingress
        .telemetry
        .fallback
        .lock()
        .err()
        .unwrap()
        .into_inner();
    let (disposition, lineage) = evidence(3);
    assert_eq!(
        ingress.try_publish_settings_mismatch(disposition, lineage),
        IngressOutcome::Full
    );
    drop(guard);
    authority.publish(None);
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    let marker = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap()
    .incomplete
    .unwrap();
    assert_eq!(marker.lost_rows_total, 1);
    assert_eq!(marker.lineage_overflow, 1);
    assert_eq!(marker.settings_mismatch_rows, 1);
    assert_eq!(marker.settings_mismatch_disposition_overflow, 1);
    for _ in 0..2 {
        assert!(
            receiver.try_next().unwrap().binding.id().is_none(),
            "unbound prefix cannot acquire A after poison recovery"
        );
    }
    assert_eq!(receiver.pending(), 0);
    assert_eq!(receiver.dropped(), 1);
    std::fs::remove_dir_all(root).unwrap();
}
