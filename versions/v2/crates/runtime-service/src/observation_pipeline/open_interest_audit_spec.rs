use super::open_interest_audit::{
    CaptureBindingAuthority, HistoricalAuditItem, OpenInterestAuditIngress,
    settings_mismatch_from_row,
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet, read_observation_family};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn row(sequence: u64) -> v2_market_data_binance::HistoricalOpenInterestRow {
    v2_market_data_binance::HistoricalOpenInterestRow {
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
    }
}

fn persist_audit(item: HistoricalAuditItem) {
    let recorder = item.binding.recorder().expect("bound recorder");
    if let Some(disposition) = item.disposition {
        let _ = recorder.try_record_historical_disposition(disposition);
    }
    if let Some(lineage) = item.lineage {
        let _ = recorder.try_record_loss(ObservationFamily::HistoricalOpenInterest, lineage);
    }
}

#[test]
fn stale_settings_rows_use_a_bounded_audit_lane_without_future_capture_binding() {
    let authority = CaptureBindingAuthority::default();
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority);
    for sequence in [1, 2] {
        let (disposition, lineage) =
            settings_mismatch_from_row(&row(sequence)).expect("valid stale row");
        ingress.try_publish_settings_mismatch(disposition, lineage);
    }
    let mut sequences = [
        receiver
            .try_next()
            .expect("primary or fallback")
            .disposition
            .expect("disposition")
            .request_sequence,
        receiver
            .try_next()
            .expect("remaining audit item")
            .disposition
            .expect("disposition")
            .request_sequence,
    ];
    sequences.sort_unstable();
    assert_eq!(sequences, [1, 2]);
    assert_eq!(receiver.accepted(), 2);
    assert_eq!(receiver.unbound(), 2);
    assert_eq!(receiver.dropped(), 0);
}

#[test]
fn unavailable_history_audit_does_not_count_terminal_shadow_ownership_twice() {
    let root = std::env::temp_dir().join(format!(
        "v2-oi-audit-shadow-once-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let capture = BaseCaptureRunId::new("shadow-ownership").unwrap();
    let family = ObservationFamily::HistoricalOpenInterest;
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &capture,
        family,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture.clone(), 4, 2)
            .unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());
    let history = Arc::new(
        super::open_interest_source::supervisor::OpenInterestHistorySupervisor::start().unwrap(),
    );
    let mut owner = super::open_interest_owner::OpenInterestOwner::new(
        &settings,
        Arc::new(std::sync::RwLock::new(None)),
        history,
        ingress.clone(),
    );
    let (disposition, lineage) = settings_mismatch_from_row(&row(31)).unwrap();
    ingress.try_publish_settings_mismatch(disposition, lineage);
    owner.apply_audit(receiver.try_next().unwrap());
    authority.publish(None);
    drop(owner);
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &capture,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker = stored.incomplete.unwrap();
    assert_eq!(
        marker.lost_rows_total, 1,
        "retained terminal loss is not a second epoch overflow"
    );
    assert_eq!(
        marker.settings_mismatch_rows, 1,
        "retained disposition is not a second overflow"
    );
    assert_eq!(marker.lineage_overflow, 0);
    assert_eq!(marker.settings_mismatch_disposition_overflow, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn settings_mismatch_lineage_preserves_the_original_request_tuple() {
    let (disposition, lineage) = settings_mismatch_from_row(&row(4)).expect("valid stale row");
    assert_eq!(disposition.kind_code, 4);
    assert_eq!(disposition.source_revision, 7);
    assert_eq!(lineage.cause_code, 3);
    let tuple = lineage.historical_tuple.expect("historical tuple");
    assert_eq!((tuple.source_revision, tuple.source_fingerprint), (7, 99));
    assert_eq!(tuple.open_interest_bits, 2.5_f64.to_bits());
}

#[test]
fn closure_waits_for_external_audit_and_keeps_internal_bound_drain_available() {
    use super::ingress::{IngressOutcome, ObservationIngress};
    use crate::observation_pipeline_spec::PausedPublication;

    let root = std::env::temp_dir().join(format!(
        "v2-oi-audit-close-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let capture = BaseCaptureRunId::new("audit-close-capture").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture.clone(), 8, 2)
            .unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder)));
    let (ordinary, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, mut receiver) = OpenInterestAuditIngress::bounded_with_gate(
        1,
        authority.clone(),
        ordinary.publication_gate(),
    );
    let producer = audit.clone();
    let (disposition, lineage) = settings_mismatch_from_row(&row(21)).unwrap();
    let paused = PausedPublication::spawn(move |entered, resume| {
        producer.try_publish_settings_mismatch_observed(disposition, lineage, || {
            entered.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
        })
    });
    paused.wait_entered();
    ordinary.close();
    assert!(
        !ordinary.publishers_finished(),
        "audit admission owns a live lease"
    );
    assert_eq!(receiver.pending(), 0);
    assert_eq!(paused.finish(), IngressOutcome::Accepted);
    assert!(ordinary.publishers_finished());
    assert_eq!(receiver.pending(), 1);
    let admitted = receiver
        .try_next()
        .expect("admitted audit must drain after close");
    assert_eq!(admitted.binding.id(), Some(&capture));
    let binding = admitted.binding.clone();
    persist_audit(admitted);

    let before = (receiver.accepted(), receiver.dropped(), receiver.unbound());
    let (disposition, lineage) = settings_mismatch_from_row(&row(22)).unwrap();
    assert_eq!(
        audit.try_publish_settings_mismatch(disposition.clone(), lineage.clone()),
        IngressOutcome::Unavailable
    );
    assert_eq!(
        (receiver.accepted(), receiver.dropped(), receiver.unbound()),
        before
    );
    assert_eq!(receiver.pending(), 0);
    audit.try_publish_disposition_bound(disposition, Some(lineage), binding);
    assert_eq!(
        receiver.pending(),
        1,
        "internal admitted work remains drainable"
    );
    let internal = receiver.try_next().unwrap();
    assert_eq!(internal.binding.id(), Some(&capture));
    persist_audit(internal);
    assert_eq!(receiver.pending(), 0);
    authority.publish(None);
    drop(audit);
    drop(receiver);
    Arc::try_unwrap(recorder)
        .ok()
        .expect("final recorder reference")
        .close()
        .unwrap();
    let stored = read_observation_family(
        &root,
        &capture,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    let sequences: Vec<_> = stored
        .historical_dispositions
        .iter()
        .map(|item| item.request_sequence)
        .collect();
    assert_eq!(sequences, [21, 22]);
    assert_eq!(stored.losses.len(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn capture_retirement_waits_for_the_exact_bound_audit_consumer() {
    let root = std::env::temp_dir().join(format!(
        "v2-oi-audit-retirement-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).expect("settings");
    let recorder = Arc::new(
        ObservationRecorderSet::start(
            root.clone(),
            settings,
            BaseCaptureRunId::new("audit-capture").unwrap(),
            4,
            2,
        )
        .expect("recorder"),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder)));
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());
    let (disposition, lineage) = settings_mismatch_from_row(&row(9)).unwrap();
    ingress.try_publish_settings_mismatch(disposition, lineage);
    let item = receiver.try_next().expect("bound audit item");

    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (retired_tx, retired_rx) = mpsc::sync_channel(1);
    let retire_authority = authority.clone();
    let retire = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        retire_authority.publish(None);
        retired_tx.send(()).unwrap();
    });
    started_rx.recv().unwrap();
    assert!(retired_rx.recv_timeout(Duration::from_millis(20)).is_err());
    let deadline = Instant::now() + Duration::from_secs(1);
    let observed_closed = loop {
        if !authority.has_active_epoch() {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        std::thread::yield_now();
    };
    // A NEW try-read can legitimately be busy again; assert the successful
    // observation, not a second unrelated sampling of the conservative query.
    assert!(
        observed_closed,
        "capture retirement did not close admission"
    );
    drop(item);
    retired_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("retirement completes after consumer release");
    retire.join().unwrap();
    drop(ingress);
    drop(receiver);
    Arc::try_unwrap(recorder)
        .ok()
        .expect("test owns final recorder reference")
        .close()
        .unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn saturated_audit_lane_attributes_exact_overflow_to_the_bound_capture() {
    let root = std::env::temp_dir().join(format!(
        "v2-oi-audit-overflow-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).expect("settings");
    let capture = BaseCaptureRunId::new("audit-overflow-capture").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture.clone(), 4, 2)
            .expect("recorder"),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder)));
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());

    for sequence in 1..=3 {
        let (mut disposition, lineage) =
            settings_mismatch_from_row(&row(sequence)).expect("valid row");
        disposition.kind_code = 2;
        ingress.try_publish_disposition(disposition, Some(lineage));
    }
    assert_eq!(receiver.dropped(), 1);
    while let Some(item) = receiver.try_next() {
        drop(item);
    }
    authority.publish(None);
    drop(ingress);
    drop(receiver);
    Arc::try_unwrap(recorder)
        .ok()
        .expect("test owns final recorder reference")
        .close()
        .unwrap();

    let stored = read_observation_family(
        &root,
        &capture,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .expect("overflow-only capture");
    assert_eq!(stored.lineage_overflow, 1);
    assert_eq!(stored.changed_tuple_disposition_overflow, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn audit_rotation_keeps_rows_lineage_and_overflow_inside_the_exact_capture() {
    let root = std::env::temp_dir().join(format!(
        "v2-oi-audit-rotation-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).expect("settings");
    let capture_a = BaseCaptureRunId::new("audit-rotation-a").unwrap();
    let capture_b = BaseCaptureRunId::new("audit-rotation-b").unwrap();
    let recorder_a = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture_a.clone(), 4, 2)
            .unwrap(),
    );
    let recorder_b = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture_b.clone(), 4, 2)
            .unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder_a)));
    let (ingress, mut receiver) = OpenInterestAuditIngress::bounded(1, authority.clone());

    for sequence in 1..=3 {
        let (disposition, lineage) = settings_mismatch_from_row(&row(sequence)).unwrap();
        ingress.try_publish_disposition(disposition, Some(lineage));
    }
    while let Some(item) = receiver.try_next() {
        persist_audit(item);
    }
    authority.publish(Some(Arc::clone(&recorder_b)));
    for sequence in 11..=13 {
        let (disposition, lineage) = settings_mismatch_from_row(&row(sequence)).unwrap();
        ingress.try_publish_disposition(disposition, Some(lineage));
    }
    while let Some(item) = receiver.try_next() {
        persist_audit(item);
    }
    authority.publish(None);
    drop(ingress);
    drop(receiver);
    Arc::try_unwrap(recorder_a)
        .ok()
        .expect("capture A recorder")
        .close()
        .unwrap();
    Arc::try_unwrap(recorder_b)
        .ok()
        .expect("capture B recorder")
        .close()
        .unwrap();

    for (capture, range) in [(capture_a, 1..=3), (capture_b, 11..=13)] {
        let stored = read_observation_family(
            &root,
            &capture,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::HistoricalOpenInterest,
        )
        .unwrap();
        assert_eq!(stored.historical_dispositions.len(), 2);
        assert_eq!(stored.losses.len(), 2);
        assert_eq!(stored.settings_mismatch_disposition_overflow, 1);
        assert_eq!(stored.lineage_overflow, 1);
        assert!(
            stored
                .historical_dispositions
                .iter()
                .all(|item| range.contains(&item.request_sequence))
        );
    }
    fs::remove_dir_all(root).unwrap();
}
