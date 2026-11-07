use super::*;
use crate::observation::{
    BaseCaptureRunId, ObservationAdmission, ObservationRecorderSet, RecorderTestGate,
    read_observation_family,
};
use std::fs;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

#[test]
fn poisoned_recorder_lifecycle_must_join_its_actual_worker_before_close_returns() {
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    let (root, settings, base) = fixture("poisoned-lifecycle-join");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    let status = recorder.families[0].status.clone();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = recorder.families[0].lifecycle.write().unwrap();
            panic!("controlled recorder lifecycle poison");
        }))
        .is_err()
    );
    let (started, wait_started) = mpsc::sync_channel(1);
    let (outcome, wait_outcome) = mpsc::sync_channel(1);
    let closer = thread::spawn(move || {
        started.send(()).unwrap();
        outcome.send(recorder.close()).unwrap();
    });
    wait_started.recv_timeout(Duration::from_secs(2)).unwrap();
    let premature = wait_outcome.recv_timeout(Duration::from_millis(100));
    gate.release();
    let result = premature
        .clone()
        .unwrap_or_else(|_| wait_outcome.recv_timeout(Duration::from_secs(2)).unwrap());
    let deadline = Instant::now() + Duration::from_secs(2);
    while !closer.is_finished() || status.lifecycle() != ObservationRecorderLifecycle::Terminal {
        assert!(
            Instant::now() < deadline,
            "controlled recorder cleanup did not finish"
        );
        thread::yield_now();
    }
    closer.join().unwrap();
    assert!(result.is_err(), "poison remains an explicit close failure");
    assert!(result.unwrap_err().contains("recorder lifecycle poisoned"));
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert_eq!(stored.incomplete.unwrap().lost_rows_total, 0);
    fs::remove_dir_all(root).unwrap();
    assert!(
        premature.is_err(),
        "close returned while its actual worker was still held by the test gate"
    );
}

struct ReleaseOnDrop(RecorderTestGate);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn fixture(label: &str) -> (std::path::PathBuf, SharedSettingsSnapshot, BaseCaptureRunId) {
    let root = std::env::temp_dir().join(format!(
        "v2-loss-accounting-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.loss_lineage_capacity = 2;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    (
        root,
        settings,
        BaseCaptureRunId::new("metadata-owner").unwrap(),
    )
}

#[test]
fn accounting_failure_quality_is_atomic_monotonic_and_creates_no_fake_rows() {
    let (root, settings, base) = fixture("quality-failure");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    // Even contended recorder state cannot block this quality-only operation.
    let family = &recorder.families[0];
    let lifecycle = family.lifecycle.write().unwrap();
    let error = family.status.last_error.lock().unwrap();
    recorder.mark_accounting_failed(ObservationFamily::ExecutedTrade);
    recorder.mark_accounting_failed(ObservationFamily::ExecutedTrade);
    assert_eq!(family.status.metadata_state.load(Ordering::Acquire), 2);
    assert_eq!(family.status.drops.load(Ordering::Acquire), 0);
    assert_eq!(family.status.lineage_overflow.load(Ordering::Acquire), 0);
    drop(error);
    drop(lifecycle);
    gate.release();
    assert!(
        recorder
            .close()
            .unwrap_err()
            .contains("unaccounted observation metadata")
    );
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert!(stored.records.is_empty());
    let marker = stored
        .incomplete
        .expect("quality failure prevents COMPLETE");
    assert_eq!(marker.lost_rows_total, 0);
    assert!(marker.losses.is_empty());
    assert_eq!(marker.lineage_overflow, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn contended_lifecycle_cannot_publish_clean_completion_without_its_loss() {
    let (root, settings, base) = fixture("contended");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    let lifecycle = recorder.families[0].lifecycle.write().unwrap();
    assert_eq!(
        recorder.try_record_loss(
            ObservationFamily::ExecutedTrade,
            ObservationLossLineage::legacy(7, 9, 10, 11),
        ),
        ObservationAdmission::Unavailable
    );
    drop(lifecycle);
    gate.release();
    assert!(
        recorder.close().is_err(),
        "shadow-only metadata must prevent clean completion"
    );
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let marker = stored.incomplete.expect("terminal loss evidence");
    assert_eq!(marker.lost_rows_total, 1);
    assert_eq!(marker.losses[0].provider_sequence, 9);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loss_and_overflow_transfer_is_owned_once_across_finalization_alternatives() {
    let (root, settings, base) = fixture("once");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    for sequence in 1..=3 {
        let result = recorder.try_record_loss_accounted(
            ObservationFamily::ExecutedTrade,
            ObservationLossLineage::legacy(7, sequence, sequence, sequence + 1),
        );
        assert_eq!(
            result.admission,
            if sequence < 3 {
                ObservationAdmission::Accepted
            } else {
                ObservationAdmission::Full
            }
        );
        assert_eq!(
            result.retention,
            if sequence < 3 {
                ObservationLossRetention::Exact
            } else {
                ObservationLossRetention::Overflow
            }
        );
    }
    assert_eq!(
        recorder.try_record_lineage_overflow_accounted(ObservationFamily::ExecutedTrade, 4),
        ObservationLossAccounting {
            admission: ObservationAdmission::Accepted,
            retention: ObservationLossRetention::Overflow,
        }
    );
    gate.release();
    recorder.close().unwrap();
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert!(stored.incomplete.is_none());
    assert_eq!(stored.losses.len(), 2);
    assert_eq!(
        stored.lineage_overflow, 5,
        "shadow counters must not be added to live counters"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn shadow_and_lifecycle_contention_still_transfer_one_bounded_overflow() {
    let (root, settings, base) = fixture("shadow-contended");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    let status = &recorder.families[0].status;
    let shadow = status.full_capture_losses.lock().unwrap();
    let lifecycle = recorder.families[0].lifecycle.write().unwrap();
    assert_eq!(
        recorder.try_record_loss_accounted(
            ObservationFamily::ExecutedTrade,
            ObservationLossLineage::legacy(7, 1, 2, 3)
        ),
        ObservationLossAccounting {
            admission: ObservationAdmission::Unavailable,
            retention: ObservationLossRetention::Overflow,
        }
    );
    drop(lifecycle);
    drop(shadow);
    gate.release();
    assert!(recorder.close().is_err());
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let marker = stored.incomplete.unwrap();
    assert_eq!(marker.lost_rows_total, 1);
    assert_eq!(marker.lineage_overflow, 1);
    assert!(marker.losses.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_lineage_remains_unaccounted_and_metadata_state_cannot_downgrade() {
    let (root, settings, base) = fixture("invalid");
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    let mut invalid = ObservationLossLineage::legacy(7, 1, 2, 3);
    invalid.cause_code = 99;
    assert_eq!(
        recorder
            .try_record_loss_accounted(ObservationFamily::ExecutedTrade, invalid)
            .retention,
        ObservationLossRetention::Unaccounted
    );
    let lifecycle = recorder.families[0].lifecycle.write().unwrap();
    assert_eq!(
        recorder
            .try_record_loss_accounted(
                ObservationFamily::ExecutedTrade,
                ObservationLossLineage::legacy(7, 2, 3, 4)
            )
            .retention,
        ObservationLossRetention::Exact
    );
    assert_eq!(
        recorder.families[0]
            .status
            .metadata_state
            .load(Ordering::Acquire),
        2
    );
    drop(lifecycle);
    gate.release();
    let error = recorder.close().unwrap_err();
    assert!(error.contains("unaccounted observation metadata"));
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert_eq!(
        stored.incomplete.unwrap().lost_rows_total,
        1,
        "invalid evidence must not be acknowledged as retained"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ordinary_shadow_memory_is_small_and_history_capacity_is_unchanged() {
    for capacity in [1, 2, 64, 4096] {
        let ordinary = RecorderStatus::new(1, capacity, 128, false);
        assert_eq!(ordinary.loss_shadow_capacity, capacity.min(32));
        assert_eq!(
            ordinary.full_capture_losses.lock().unwrap().capacity(),
            capacity.min(32)
        );
        for sequence in 1..=40 {
            ordinary.shadow_loss(&ObservationLossLineage::legacy(
                7,
                sequence,
                sequence,
                sequence + 1,
            ));
        }
        let (losses, overflow) = ordinary.full_capture_lineage().unwrap();
        assert_eq!(losses.len(), capacity.min(32));
        assert_eq!(losses.len() as u64 + overflow, 40);
        assert_eq!(
            RecorderStatus::new(1, capacity, 128, true).loss_shadow_capacity,
            capacity
        );
    }
    let bound = ObservationFamily::ALL.len() * 32 * std::mem::size_of::<ObservationLossLineage>();
    assert!(
        bound <= 64 * 1024,
        "ordinary shadow prefix bound {bound} exceeds 64 KiB"
    );
    eprintln!("ORDINARY_LOSS_SHADOW_BOUND_BYTES={bound}");
}

#[test]
fn terminal_ordinary_family_retains_final_loss_or_reports_marker_write_failure() {
    for restore_root in [true, false] {
        let (root, settings, base) = fixture("terminal-worker");
        let family = ObservationFamily::ExecutedTrade;
        let family_root = ObservationRecorderSet::family_root(
            &root,
            settings.revision(),
            settings.fingerprint(),
            &base,
            family,
        );
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            settings.clone(),
            base.clone(),
            1,
            2,
            family,
        )
        .unwrap();
        let _release = ReleaseOnDrop(gate.clone());
        fs::remove_dir_all(&family_root).unwrap();
        fs::write(&family_root, b"force owned test worker failure").unwrap();
        gate.release();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while recorder.status(family).lifecycle != ObservationRecorderLifecycle::Terminal {
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not terminate"
            );
            std::thread::yield_now();
        }
        assert_eq!(
            recorder
                .try_record_loss_accounted(family, ObservationLossLineage::legacy(7, 99, 100, 101)),
            ObservationLossAccounting {
                admission: ObservationAdmission::Unavailable,
                retention: ObservationLossRetention::Exact,
            }
        );
        if restore_root {
            fs::remove_file(&family_root).unwrap();
            fs::create_dir_all(&family_root).unwrap();
        }
        assert!(
            recorder.close().is_err(),
            "terminal or marker failure must remain observable"
        );
        if restore_root {
            let stored = read_observation_family(
                &root,
                &base,
                settings.revision(),
                settings.fingerprint(),
                family,
            )
            .unwrap();
            let marker = stored.incomplete.unwrap();
            assert_eq!(marker.failure_reason_code, 2);
            assert_eq!(marker.lost_rows_total, 1);
            assert_eq!(marker.losses[0].provider_sequence, 99);
        } else {
            assert!(
                read_observation_family(
                    &root,
                    &base,
                    settings.revision(),
                    settings.fingerprint(),
                    family
                )
                .is_err()
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn unaccounted_metadata_fails_close_even_when_no_family_worker_started() {
    let (root, settings, base) = fixture("invalid-no-worker");
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &base,
        ObservationFamily::ExecutedTrade,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    let recorder = ObservationRecorderSet::start(root.clone(), settings, base, 1, 2).unwrap();
    let mut invalid = ObservationLossLineage::legacy(7, 1, 2, 3);
    invalid.cause_code = 99;
    assert_eq!(
        recorder
            .try_record_loss_accounted(ObservationFamily::ExecutedTrade, invalid)
            .retention,
        ObservationLossRetention::Unaccounted
    );
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    assert!(
        recorder
            .close()
            .unwrap_err()
            .contains("unaccounted observation metadata")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn historical_disposition_retention_is_separate_from_unavailable_admission() {
    use crate::observation::{
        HistoricalDispositionAccounting, HistoricalDispositionAdmission,
        HistoricalOpenInterestDisposition,
    };
    let (root, original, base) = fixture("disposition");
    let mut candidate = original.candidate().clone();
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let family = ObservationFamily::HistoricalOpenInterest;
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        family,
    )
    .unwrap();
    let _release = ReleaseOnDrop(gate.clone());
    let status = &recorder.families[usize::from(family.code() - 1)];
    let lifecycle = status.lifecycle.write().unwrap();
    for sequence in 1..=3 {
        let result = recorder.try_record_historical_disposition_accounted(
            HistoricalOpenInterestDisposition {
                schema_version: 1,
                kind_code: 1,
                pair: "BTCUSDT".to_owned(),
                period: "5m".to_owned(),
                period_end_us: sequence,
                open_interest_bits: 1.0_f64.to_bits(),
                provider_value_bits: 2.0_f64.to_bits(),
                source_generation: 7,
                request_sequence: sequence,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
                receive_time_us: sequence + 1,
            },
        );
        assert_eq!(
            result,
            HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Unavailable,
                retention: if sequence < 3 {
                    ObservationLossRetention::Exact
                } else {
                    ObservationLossRetention::Overflow
                },
            }
        );
    }
    drop(lifecycle);
    gate.release();
    assert!(recorder.close().is_err());
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker = stored.incomplete.unwrap();
    assert_eq!(
        marker.lost_rows_total, 0,
        "a disposition is not a lost provider row"
    );
    assert_eq!(marker.duplicate_rows, 3);
    assert_eq!(marker.dispositions.len(), 2);
    assert_eq!(marker.duplicate_disposition_overflow, 1);
    fs::remove_dir_all(root).unwrap();
}
