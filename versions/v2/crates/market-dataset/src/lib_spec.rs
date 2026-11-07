use std::{
    fs,
    sync::{Arc, Mutex, atomic::AtomicU64},
    time::Instant,
};

use sha2::{Digest, Sha256};
use v2_runtime_core::{
    BookApplyOutcome, BookDepth, BookLevel, ContextAggregator, DepthDelta, DepthSnapshot,
    EvidenceSnapshot, INTERNAL_MEASUREMENT_SCHEMA_VERSION, InstrumentGrid, LocalOrderBook,
    MarketEvent, MarketEvidenceStage, MarketObservationKind, MarketObservationSnapshot,
    SettingsCandidate, SettingsPort,
};

use crate::{
    AsyncDatasetRecorder, CompatibleDatasetSegment, DatasetRecord, SegmentManifest,
    capture_run::{CAPTURE_COMPLETION_SCHEMA_VERSION, CaptureRunCompletion, manifest_root},
    continuity::SequenceCursor,
    parquet_segment::{SegmentWriteRequest, fail_next_final_directory_sync, write_segment},
    read_compatible_segment,
    recorder::RecorderCommand,
    recorder_completion::{fail_next_completion_directory_sync, sync_completion_directory},
    recorder_status::WorkerStatus,
    recorder_storage::{enforce_run_retention, flush_rows, recover_abandoned_runs},
    recorder_worker::SegmentBuffer,
    verify_capture_run,
};

fn rewrite_completion_marker(run_root: &std::path::Path) {
    let (segment_count, manifest_root_sha256) = manifest_root(run_root).unwrap();
    let marker = CaptureRunCompletion {
        schema_version: CAPTURE_COMPLETION_SCHEMA_VERSION,
        capture_run_id: run_root.file_name().unwrap().to_string_lossy().to_string(),
        complete: true,
        segment_count,
        manifest_root_sha256,
    };
    fs::write(
        run_root.join("run.complete.json"),
        serde_json::to_vec(&marker).unwrap(),
    )
    .unwrap();
}

fn recorder_settings(
    name: &str,
    segment_rows: usize,
) -> (v2_runtime_core::SharedSettingsSnapshot, std::path::PathBuf) {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.segment_rows = segment_rows;
    let shared = settings.apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-dataset-{name}-{}-{segment_rows}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    (shared, root)
}

fn unavailable_record() -> DatasetRecord {
    DatasetRecord::from_evidence(&EvidenceSnapshot::unavailable())
}

#[test]
fn recorder_writes_parquet_and_complete_manifest_off_path() {
    let (shared, root) = recorder_settings("write", 2);
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    assert!(run_root.join("run.active").is_file());
    let files = fs::read_dir(&run_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    let parquet = files
        .iter()
        .find(|path| path.extension().is_some_and(|value| value == "parquet"))
        .unwrap();
    let manifest_path = files
        .iter()
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .unwrap();
    let parquet_bytes = fs::read(parquet).unwrap();
    assert_eq!(&parquet_bytes[..4], b"PAR1");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.row_count, 2);
    assert_eq!(
        manifest.measurement_schema_version,
        INTERNAL_MEASUREMENT_SCHEMA_VERSION
    );
    assert!(manifest.complete);
    let recorder_status = recorder.status();
    assert_eq!(recorder_status.recorder_latency.count, 1);
    assert_eq!(recorder_status.segment_write_latency.count, 1);
    assert_eq!(recorder_status.manifest_write_latency.count, 1);
    assert!(recorder_status.last_segment_bytes > 0);
    assert_eq!(
        recorder_status.recorder_latency.current_us,
        Some(recorder_status.recorder_lag_us)
    );
    assert_eq!(
        manifest.checksum_sha256,
        format!("{:x}", Sha256::digest(parquet_bytes))
    );
    assert!(Arc::ptr_eq(&recorder.settings_snapshot().unwrap(), &shared));
    drop(recorder);
    assert!(!run_root.join("run.active").exists());
    assert!(verify_capture_run(&run_root).complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn failed_completion_directory_sync_keeps_the_run_active_and_unretained() {
    let (shared, root) = recorder_settings("completion-sync-failure", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    fail_next_completion_directory_sync(&run_root);
    let unrelated = root.join("unrelated-sync");
    fs::create_dir(&unrelated).unwrap();
    sync_completion_directory(&unrelated).unwrap();
    fs::remove_dir(&unrelated).unwrap();
    drop(recorder);

    assert!(run_root.join("run.complete.json").is_file());
    assert!(run_root.join("run.active").is_file());
    assert!(!verify_capture_run(&run_root).complete);
    assert_eq!(recover_abandoned_runs(&root).unwrap(), 1);
    enforce_run_retention(&root, 0);
    assert!(
        run_root.is_dir(),
        "retention must ignore uncertain completion"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn active_capture_is_not_replay_complete_until_clean_shutdown() {
    let (shared, root) = recorder_settings("active-completion-gate", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    let active = verify_capture_run(&run_root);
    assert!(!active.complete);
    assert!(
        active
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("active"))
    );
    drop(recorder);
    assert!(!run_root.join("run.active").exists());
    assert!(verify_capture_run(&run_root).complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn completion_marker_binds_segment_count_and_manifest_root() {
    let (shared, root) = recorder_settings("completion-root", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);

    let marker_path = run_root.join("run.complete.json");
    let original = fs::read(&marker_path).unwrap();
    let mut marker: serde_json::Value = serde_json::from_slice(&original).unwrap();
    marker["segment_count"] = serde_json::json!(99);
    fs::write(&marker_path, serde_json::to_vec(&marker).unwrap()).unwrap();
    assert!(
        verify_capture_run(&run_root)
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("capture completion root disagrees"))
    );

    fs::write(&marker_path, original).unwrap();
    assert!(verify_capture_run(&run_root).complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn malformed_completion_is_recovered_as_abandoned_and_never_retained_as_complete() {
    let root = std::env::temp_dir().join(format!(
        "v2-dataset-malformed-completion-{}",
        std::process::id()
    ));
    let run = root.join("run-malformed");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&run).unwrap();
    fs::write(run.join("run.complete.json"), b"{torn").unwrap();

    assert_eq!(recover_abandoned_runs(&root).unwrap(), 1);
    assert!(run.join("run.abandoned.json").is_file());
    enforce_run_retention(&root, 0);
    assert!(run.is_dir(), "retention must ignore unverified runs");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn saturated_recorder_drops_without_waiting() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.queue_capacity = 1;
    candidate.dataset_policy.segment_rows = 1;
    let shared = settings.apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!("v2-dataset-saturation-{}", std::process::id()));
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    for _ in 0..10_000 {
        recorder.try_record(unavailable_record());
    }
    recorder.flush().unwrap();
    let status = recorder.status();
    assert!(status.queue.drops > 0);
    assert!(status.queue.high_water_mark <= status.queue.capacity);
    let run_root = root.join(&recorder.status().capture_run_id);
    let manifests = fs::read_dir(&run_root)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .map(|entry| {
            serde_json::from_slice::<SegmentManifest>(&fs::read(entry.path()).unwrap()).unwrap()
        })
        .collect::<Vec<_>>();
    let incomplete = manifests.iter().any(|manifest| {
        !manifest.complete
            && manifest
                .incomplete_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("queue drops"))
    });
    assert!(incomplete);
    assert!(manifests.iter().any(|manifest| {
        manifest.loss_ranges.iter().any(|range| {
            range.stage == "recorder-handoff"
                && range.source == "market-evidence"
                && range.event_family == "market_evidence"
                && range.source_generation == 0
                && range.count > 0
        })
    }));
    drop(recorder);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn recorder_loss_handoff_preserves_each_generation_and_sequence_range() {
    let (shared, root) = recorder_settings("exact-loss-handoff", 4);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    for (generation, first, last, previous) in [(7, 101, 105, 100), (8, 201, 203, 200)] {
        let mut row = unavailable_record();
        row.source = "binance-public-futures".to_owned();
        row.instrument = "BTCUSDT".to_owned();
        row.event_family = "depth".to_owned();
        row.source_generation = generation;
        row.sequence_first = first;
        row.sequence = last;
        row.previous_sequence = Some(previous);
        recorder
            .sender
            .as_ref()
            .unwrap()
            .try_send(RecorderCommand::Loss(Box::new(row), Instant::now()))
            .unwrap();
    }
    recorder.flush().unwrap();
    let manifest_path = root
        .join(&recorder.status().capture_run_id)
        .join("segment-00000000000000000001.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.loss_ranges.len(), 2);
    assert_eq!(manifest.loss_ranges[0].source_generation, 7);
    assert_eq!(manifest.loss_ranges[0].after_sequence, 101);
    assert_eq!(manifest.loss_ranges[0].before_sequence, 105);
    assert_eq!(manifest.loss_ranges[1].source_generation, 8);
    assert_eq!(manifest.loss_ranges[1].after_sequence, 201);
    assert_eq!(manifest.loss_ranges[1].before_sequence, 203);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn recorder_latency_includes_queue_to_persistence_age() {
    let (shared, root) = recorder_settings("lag", 100);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    std::thread::sleep(std::time::Duration::from_millis(2));
    recorder.flush().unwrap();
    let status = recorder.status();
    assert!(
        status
            .recorder_latency
            .current_us
            .is_some_and(|value| value >= 1_000)
    );
    assert_eq!(status.recorder_latency.count, 1);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn active_capture_run_retains_immutable_segments() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.segment_rows = 1;
    candidate.dataset_policy.retention_segments = 2;
    let shared = settings.apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!("v2-dataset-retention-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    for _ in 0..3 {
        recorder.try_record(unavailable_record());
        recorder.flush().unwrap();
    }
    let run_root = root.join(&recorder.status().capture_run_id);
    let files = fs::read_dir(&run_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert_eq!(
        files
            .iter()
            .filter(|path| path.extension().is_some_and(|value| value == "parquet"))
            .count(),
        3
    );
    assert_eq!(recorder.status().segments, 3);
    drop(recorder);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn retention_deletes_only_replay_complete_runs_and_preserves_loss_lineage() {
    let (shared, root) = recorder_settings("verified-retention", 1);
    let clean = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    clean.try_record(unavailable_record());
    clean.flush().unwrap();
    let clean_root = root.join(&clean.status().capture_run_id);
    drop(clean);
    assert!(verify_capture_run(&clean_root).complete);

    let lossy = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    assert!(lossy.try_record_exact_loss(DatasetRecord::loss_marker(
        "test-upstream-loss",
        2,
        "BTCUSDT",
        10,
        shared.revision(),
        shared.fingerprint(),
    )));
    lossy.flush().unwrap();
    let lossy_root = root.join(&lossy.status().capture_run_id);
    drop(lossy);
    assert!(!verify_capture_run(&lossy_root).complete);

    enforce_run_retention(&root, 0);
    assert!(
        !clean_root.exists(),
        "verified clean run should be eligible"
    );
    assert!(
        lossy_root.is_dir(),
        "loss-bearing replay-incomplete run must be retained"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn recorder_restart_allocates_a_new_run_without_overwriting_old_bytes() {
    let (shared, root) = recorder_settings("restart", 1);
    let first = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    first.try_record(unavailable_record());
    first.flush().unwrap();
    let first_id = first.status().capture_run_id;
    let first_path = root
        .join(&first_id)
        .join("segment-00000000000000000001.parquet");
    let before = fs::read(&first_path).unwrap();
    drop(first);
    let second = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    second.try_record(unavailable_record());
    second.flush().unwrap();
    assert_ne!(first_id, second.status().capture_run_id);
    assert_eq!(before, fs::read(first_path).unwrap());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn recorder_shutdown_cannot_mark_unpersisted_rows_complete() {
    let (shared, root) = recorder_settings("incomplete-shutdown", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    let blocker = run_root.join("segment-00000000000000000001.manifest.json");
    fs::write(&blocker, b"occupied").unwrap();

    recorder.try_record(unavailable_record());
    assert!(recorder.flush().is_err());
    drop(recorder);

    assert!(!run_root.join("run.complete.json").exists());
    assert_eq!(fs::read(blocker).unwrap(), b"occupied");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn depth_payload_is_typed_json_with_exact_ticks_and_no_debug_text() {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let event = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 7,
        source_generation: 3,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 10,
        received_time_us: 11,
    });
    let row = DatasetRecord::from_market_event(&event);
    let payload: serde_json::Value = serde_json::from_str(&row.payload_json).unwrap();
    assert_eq!(payload["bids"][0], serde_json::json!([1002, 3]));
    assert!(!row.payload_json.contains("DepthSnapshot"));
    assert_eq!(row.source_generation, 3);
    let _type_proof = BookLevel {
        price: 1.0,
        quantity: 1.0,
    };
}

#[test]
fn depth_continuity_uses_pu_instead_of_assuming_consecutive_update_ids() {
    let (shared, root) = recorder_settings("depth-pu", 3);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let snapshot = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 7,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 10,
        received_time_us: 11,
    });
    let first_delta = MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 90,
        final_update_id: 160,
        previous_final_update_id: Some(80),
        source_generation: 7,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.005").unwrap()],
        asks: vec![],
        exchange_time_us: 12,
        received_time_us: 13,
    });
    let second_delta = MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 200,
        final_update_id: 220,
        previous_final_update_id: Some(160),
        source_generation: 7,
        grid,
        bids: vec![],
        asks: vec![grid.parse_exact_level("100.30", "0.006").unwrap()],
        exchange_time_us: 14,
        received_time_us: 15,
    });
    recorder.try_record(DatasetRecord::from_market_event(&snapshot));
    recorder.try_record(DatasetRecord::from_market_event(&first_delta));
    recorder.try_record(DatasetRecord::from_market_event(&second_delta));
    recorder.flush().unwrap();
    let manifest_path = root
        .join(&recorder.status().capture_run_id)
        .join("segment-00000000000000000001.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.sequence_gaps, 0);
    assert!(manifest.complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn interleaving_cannot_hide_a_per_source_sequence_gap() {
    let (shared, root) = recorder_settings("gap", 4);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    for (source, sequence) in [("A", 1), ("B", 1), ("A", 3), ("B", 2)] {
        let mut row = unavailable_record();
        row.source = source.to_owned();
        row.instrument = "BTCUSDT".to_owned();
        row.event_family = "depth".to_owned();
        row.sequence_first = sequence;
        row.sequence = sequence;
        row.previous_sequence = sequence.checked_sub(1);
        recorder.try_record(row);
    }
    recorder.flush().unwrap();
    let manifest_path = root
        .join(&recorder.status().capture_run_id)
        .join("segment-00000000000000000001.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.sequence_gaps, 1);
    assert!(manifest.loss_ranges.iter().any(|range| range.source == "A"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn segment_boundary_cannot_hide_a_sequence_gap() {
    let (shared, root) = recorder_settings("segment-gap", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    for sequence in [1, 3] {
        let mut row = unavailable_record();
        row.source = "A".to_owned();
        row.instrument = "BTCUSDT".to_owned();
        row.event_family = "depth".to_owned();
        row.sequence_first = sequence;
        row.sequence = sequence;
        row.previous_sequence = sequence.checked_sub(1);
        recorder.try_record(row);
        recorder.flush().unwrap();
    }
    let manifest_path = root
        .join(&recorder.status().capture_run_id)
        .join("segment-00000000000000000002.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.sequence_gaps, 1);
    assert_eq!(manifest.loss_ranges[0].after_sequence, 1);
    assert_eq!(manifest.loss_ranges[0].before_sequence, 3);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn upstream_loss_marker_makes_capture_incomplete() {
    let (shared, root) = recorder_settings("loss-lineage", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(DatasetRecord::loss_marker(
        "market-ingress",
        2,
        "BTCUSDT",
        10,
        1,
        2,
    ));
    recorder.flush().unwrap();
    let manifest_path = root
        .join(&recorder.status().capture_run_id)
        .join("segment-00000000000000000001.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert!(!manifest.complete);
    assert_eq!(manifest.loss_ranges[0].stage, "market-ingress");
    assert_eq!(manifest.loss_ranges[0].count, 2);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn replay_verifier_reports_the_first_corrupt_segment() {
    let (shared, root) = recorder_settings("corrupt", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);
    let parquet = run_root.join("segment-00000000000000000001.parquet");
    let mut bytes = fs::read(&parquet).unwrap();
    bytes[4] ^= 0xff;
    fs::write(&parquet, bytes).unwrap();
    let integrity = verify_capture_run(&run_root);
    assert!(!integrity.complete);
    assert_eq!(
        integrity.first_divergent_input.as_deref(),
        Some("segment-00000000000000000001.parquet")
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn semantically_invalid_typed_payload_fails_replay_even_with_a_valid_checksum() {
    let (shared, root) = recorder_settings("semantic-corruption", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let mut record = DatasetRecord::from_market_event(&MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 10,
        received_time_us: 11,
    }));
    record.payload_json = r#"{"kind":"depth_snapshot","generation":1}"#.to_owned();
    recorder.try_record(record);
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);

    let integrity = verify_capture_run(&run_root);
    assert!(!integrity.complete);
    assert_eq!(
        integrity.first_divergent_input.as_deref(),
        Some("segment-00000000000000000001.parquet#row-1")
    );
    assert!(
        integrity
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("semantic replay"))
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn evidence_replay_recomputes_authority_instead_of_trusting_persisted_json() {
    let (shared, root) = recorder_settings("semantic-evidence-tamper", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    let mut record = DatasetRecord::from_evidence(&EvidenceSnapshot::unavailable());
    let mut payload: serde_json::Value = serde_json::from_str(&record.payload_json).unwrap();
    payload["families"][0]["authority"] = serde_json::json!("authoritative");
    record.payload_json = payload.to_string();
    recorder.try_record(record);
    recorder.flush().unwrap();

    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);
    let integrity = verify_capture_run(&run_root);
    assert!(!integrity.complete);
    assert!(
        integrity
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("recomputed evidence disagrees"))
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn context_replay_recomputes_cadence_counters_from_persisted_market_input() {
    let (shared, root) = recorder_settings("semantic-context-tamper", 1);
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    let mut aggregator = ContextAggregator::from_settings(Some(shared));
    let market = v2_runtime_core::MarketStateSnapshot::default();
    let context = aggregator.sample_at(5_000_000, &market, None);
    let observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 5_000_000,
        source_timestamp_us: 0,
        market,
        context,
        last_trade_price: None,
        mark_price: None,
        reference_window_us: 120_000_000,
        visible_depth: 5,
    };
    let mut record = DatasetRecord::from_context(&observation);
    let mut payload: serde_json::Value = serde_json::from_str(&record.payload_json).unwrap();
    payload["output"]["expected_samples"] = serde_json::json!(99);
    record.payload_json = payload.to_string();
    recorder.try_record(record);
    recorder.flush().unwrap();

    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);
    let integrity = verify_capture_run(&run_root);
    assert!(!integrity.complete);
    assert!(
        integrity
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("recomputed context disagrees"))
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn abandoned_partials_are_quarantined_before_a_new_capture_starts() {
    let (shared, root) = recorder_settings("crash-recovery", 1);
    fs::create_dir_all(&root).unwrap();
    let crashed = root.join("run-crashed");
    fs::create_dir_all(&crashed).unwrap();
    fs::write(
        crashed.join("segment-00000000000000000001.parquet.partial"),
        b"partial",
    )
    .unwrap();
    fs::write(
        crashed.join("segment-00000000000000000001.manifest.json.partial"),
        b"partial",
    )
    .unwrap();
    fs::write(root.join(".writer.lock"), b"4294967295\n").unwrap();

    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    assert_ne!(recorder.status().capture_run_id, "run-crashed");
    assert!(crashed.join("run.abandoned.json").is_file());
    assert!(
        crashed
            .join("segment-00000000000000000001.parquet.abandoned")
            .is_file()
    );
    assert!(
        crashed
            .join("segment-00000000000000000001.manifest.json.abandoned")
            .is_file()
    );
    assert!(
        !crashed
            .join("segment-00000000000000000001.parquet")
            .exists()
    );
    drop(recorder);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn abandoned_run_without_partial_files_is_still_marked_incomplete() {
    let (shared, root) = recorder_settings("abandoned-no-partial", 1);
    fs::create_dir_all(root.join("run-orphan")).unwrap();
    fs::write(
        root.join("run-orphan/segment-00000000000000000001.parquet"),
        b"published-without-run-marker",
    )
    .unwrap();
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    assert!(root.join("run-orphan/run.abandoned.json").is_file());
    drop(recorder);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn one_dataset_root_rejects_a_second_live_writer_and_releases_on_close() {
    let (shared, root) = recorder_settings("single-writer", 1);
    let first = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    assert!(AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).is_err());
    drop(first);
    let second = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    second.try_record(unavailable_record());
    second.flush().unwrap();
    drop(second);
    assert!(!root.join(".writer.lock").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn semantic_replay_rebuilds_book_cadence_coverage_and_authority_identity() {
    let (shared, root) = recorder_settings("semantic-replay", 4);
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let snapshot = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_000,
    };
    let delta = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 99,
        final_update_id: 101,
        previous_final_update_id: Some(97),
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.005").unwrap()],
        asks: vec![],
        exchange_time_us: 2_000_000,
        received_time_us: 2_000_000,
    };
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    assert_eq!(
        book.apply_snapshot_event(&snapshot),
        BookApplyOutcome::Applied
    );
    let snapshot_event = MarketEvent::DepthSnapshot(snapshot);
    let snapshot_book = book.snapshot();
    let mut context_owner = ContextAggregator::from_settings(Some(Arc::clone(&shared)));
    let cold_context = context_owner.snapshot();
    let mut evidence = MarketEvidenceStage::from_settings(Some(Arc::clone(&shared)));
    evidence.apply(&snapshot_event, &snapshot_book, &cold_context);
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &snapshot_event,
        &shared,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &cold_context,
    ));

    assert_eq!(book.apply_delta(&delta), BookApplyOutcome::Applied);
    let expected_book = book.snapshot();
    let delta_event = MarketEvent::Depth(delta);
    evidence.apply(&delta_event, &expected_book, &cold_context);
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &delta_event,
        &shared,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &cold_context,
    ));

    let context = context_owner.sample_at(5_000_000, &expected_book, None);
    let observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 5_000_000,
        source_timestamp_us: expected_book.last_exchange_time_us,
        market: expected_book.clone(),
        context,
        last_trade_price: None,
        mark_price: None,
        reference_window_us: shared.operation_profile().policy.fast_window_us,
        visible_depth: expected_book.depth.levels(),
    };
    recorder.try_record(DatasetRecord::from_context(&observation));
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);

    let integrity = verify_capture_run(&run_root);
    assert!(integrity.complete, "{:?}", integrity.reason);
    assert_eq!(integrity.book_checksum, Some(expected_book.checksum));
    assert_eq!(integrity.accepted_sequence, Some(101));
    assert_eq!(integrity.source_generation, Some(1));
    assert_eq!(integrity.context_last_sample_index, Some(1));
    assert_eq!(integrity.context_expected_samples, Some(1));
    assert_eq!(integrity.context_observed_samples, Some(1));
    assert!(integrity.evidence_authority_fingerprint.is_some());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn view_only_settings_rotation_preserves_one_semantically_replayable_run() {
    let port = SettingsPort::new();
    let mut first_candidate = SettingsCandidate::minimal("BTCUSDT");
    first_candidate.dataset_policy.segment_rows = 8;
    let first = port.apply(first_candidate).unwrap();
    let mut second_candidate = first.candidate().clone();
    second_candidate.book_depth = BookDepth::L20;
    let second = port.apply(second_candidate).unwrap();
    let root =
        std::env::temp_dir().join(format!("v2-dataset-view-rotation-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&first), root.clone()).unwrap();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let snapshot = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_000,
    };
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    assert_eq!(
        book.apply_snapshot_event(&snapshot),
        BookApplyOutcome::Applied
    );
    let snapshot_event = MarketEvent::DepthSnapshot(snapshot);
    let mut context = ContextAggregator::from_settings(Some(Arc::clone(&first)));
    let mut evidence = MarketEvidenceStage::from_settings(Some(Arc::clone(&first)));
    evidence.apply(&snapshot_event, &book.snapshot(), &context.snapshot());
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &snapshot_event,
        &first,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &context.snapshot(),
    ));

    recorder.rotate_settings(Arc::clone(&second)).unwrap();
    context.apply_settings_snapshot(Arc::clone(&second));
    evidence.apply_settings_snapshot(Arc::clone(&second));
    let delta = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 100,
        final_update_id: 101,
        previous_final_update_id: Some(100),
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.005").unwrap()],
        asks: vec![],
        exchange_time_us: 2_000_000,
        received_time_us: 2_000_000,
    };
    assert_eq!(book.apply_delta(&delta), BookApplyOutcome::Applied);
    let delta_event = MarketEvent::Depth(delta);
    evidence.apply(&delta_event, &book.snapshot(), &context.snapshot());
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &delta_event,
        &second,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &context.snapshot(),
    ));

    let context_snapshot = context.sample_at(5_000_000, &book.snapshot(), None);
    let observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 5_000_000,
        source_timestamp_us: 2_000_000,
        market: book.snapshot(),
        context: context_snapshot,
        last_trade_price: None,
        mark_price: None,
        reference_window_us: second.operation_profile().policy.fast_window_us,
        visible_depth: BookDepth::L20.levels(),
    };
    evidence.refresh_context(observation.observed_at_us, &observation.context);
    recorder.try_record(DatasetRecord::from_context(&observation));
    recorder.try_record(DatasetRecord::from_context_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &observation.context,
    ));
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);

    let integrity = verify_capture_run(&run_root);
    assert!(integrity.complete, "{:?}", integrity.reason);
    assert_eq!(integrity.accepted_sequence, Some(101));
    assert_eq!(integrity.source_generation, Some(1));
    assert_eq!(integrity.context_last_sample_index, Some(1));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn pair_rotation_resets_context_and_evidence_during_semantic_replay() {
    let port = SettingsPort::new();
    let mut first_candidate = SettingsCandidate::minimal("BTCUSDT");
    first_candidate.dataset_policy.segment_rows = 16;
    let first = port.apply(first_candidate).unwrap();
    let mut second_candidate = first.candidate().clone();
    second_candidate.set_pair("ETHUSDT").unwrap();
    let second = port.apply(second_candidate).unwrap();
    let root =
        std::env::temp_dir().join(format!("v2-dataset-pair-rotation-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&first), root.clone()).unwrap();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let mut context = ContextAggregator::from_settings(Some(Arc::clone(&first)));
    let mut evidence = MarketEvidenceStage::from_settings(Some(Arc::clone(&first)));

    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    let btc = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("100.30", "0.004").unwrap()],
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_000,
    });
    let MarketEvent::DepthSnapshot(btc_snapshot) = &btc else {
        unreachable!()
    };
    assert_eq!(
        book.apply_snapshot_event(btc_snapshot),
        BookApplyOutcome::Applied
    );
    evidence.apply(&btc, &book.snapshot(), &context.snapshot());
    recorder.try_record(DatasetRecord::from_attributed_market_event(&btc, &first));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &context.snapshot(),
    ));
    let btc_observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 5_000_000,
        source_timestamp_us: 1_000_000,
        market: book.snapshot(),
        context: context.sample_at(5_000_000, &book.snapshot(), None),
        last_trade_price: None,
        mark_price: None,
        reference_window_us: first.operation_profile().policy.fast_window_us,
        visible_depth: BookDepth::L5.levels(),
    };
    evidence.refresh_context(btc_observation.observed_at_us, &btc_observation.context);
    recorder.try_record(DatasetRecord::from_context(&btc_observation));
    recorder.try_record(DatasetRecord::from_context_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &btc_observation.context,
    ));

    recorder.rotate_settings(Arc::clone(&second)).unwrap();
    context.apply_settings_snapshot(Arc::clone(&second));
    evidence.apply_settings_snapshot(Arc::clone(&second));
    book = LocalOrderBook::new("ETHUSDT", BookDepth::L1000);
    let eth = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "ETHUSDT".to_owned(),
        last_update_id: 200,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("200.20", "0.003").unwrap()],
        asks: vec![grid.parse_exact_level("200.30", "0.004").unwrap()],
        exchange_time_us: 6_000_000,
        received_time_us: 6_000_000,
    });
    let MarketEvent::DepthSnapshot(eth_snapshot) = &eth else {
        unreachable!()
    };
    assert_eq!(
        book.apply_snapshot_event(eth_snapshot),
        BookApplyOutcome::Applied
    );
    evidence.apply(&eth, &book.snapshot(), &context.snapshot());
    recorder.try_record(DatasetRecord::from_attributed_market_event(&eth, &second));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &context.snapshot(),
    ));
    let eth_observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 10_000_000,
        source_timestamp_us: 6_000_000,
        market: book.snapshot(),
        context: context.sample_at(10_000_000, &book.snapshot(), None),
        last_trade_price: None,
        mark_price: None,
        reference_window_us: second.operation_profile().policy.fast_window_us,
        visible_depth: BookDepth::L5.levels(),
    };
    evidence.refresh_context(eth_observation.observed_at_us, &eth_observation.context);
    recorder.try_record(DatasetRecord::from_context(&eth_observation));
    recorder.try_record(DatasetRecord::from_context_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &eth_observation.context,
    ));
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);

    let integrity = verify_capture_run(&run_root);
    assert!(integrity.complete, "{:?}", integrity.reason);
    assert_eq!(integrity.accepted_sequence, Some(200));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn current_writer_round_trips_row_feature_version_and_rejects_unknown_schema() {
    let (shared, root) = recorder_settings("schema-compatibility", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    let mut row = unavailable_record();
    row.feature_version = "evidence-contract-test-v9".to_owned();
    row.source_fingerprint = u64::MAX;
    recorder.try_record(row);
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    let manifest_path = run_root.join("segment-00000000000000000001.manifest.json");
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    let parquet = run_root.join(&manifest.parquet_file);

    let decoded = read_compatible_segment(
        &parquet,
        manifest.schema_version,
        &manifest.feature_versions,
    )
    .unwrap();
    let CompatibleDatasetSegment::Current(rows) = decoded else {
        panic!("new writers must emit only the current schema");
    };
    assert_eq!(rows[0].feature_version, "evidence-contract-test-v9");
    assert_eq!(rows[0].source_fingerprint, u64::MAX);
    let payload: serde_json::Value = serde_json::from_str(&rows[0].payload_json).unwrap();
    assert!(payload["families"][0]["quality"]["sequence_continuous"].is_boolean());
    assert!(payload["families"][0]["limitation"].is_string());
    assert!(read_compatible_segment(&parquet, 999, &[]).is_err());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn settings_reapply_starts_attributed_run_without_mutating_prior_capture() {
    let settings = SettingsPort::new();
    let first_settings = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-dataset-settings-reapply-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let first = AsyncDatasetRecorder::start(Arc::clone(&first_settings), root.clone()).unwrap();
    first.try_record(unavailable_record());
    first.flush().unwrap();
    let first_id = first.status().capture_run_id;
    let first_segment = root
        .join(&first_id)
        .join("segment-00000000000000000001.parquet");
    let first_manifest_path = root
        .join(&first_id)
        .join("segment-00000000000000000001.manifest.json");
    let segment_before = fs::read(&first_segment).unwrap();
    let manifest_before = fs::read(&first_manifest_path).unwrap();
    drop(first);

    let second_settings = settings
        .apply(SettingsCandidate::minimal("ETHUSDT"))
        .unwrap();
    let second = AsyncDatasetRecorder::start(Arc::clone(&second_settings), root.clone()).unwrap();
    second.try_record(unavailable_record());
    second.flush().unwrap();
    let second_id = second.status().capture_run_id;
    assert_ne!(first_id, second_id);
    assert_eq!(segment_before, fs::read(first_segment).unwrap());
    assert_eq!(manifest_before, fs::read(first_manifest_path).unwrap());
    let second_manifest: SegmentManifest = serde_json::from_slice(
        &fs::read(
            root.join(&second_id)
                .join("segment-00000000000000000001.manifest.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        second_manifest.settings_revision,
        second_settings.revision()
    );
    assert_eq!(
        second_manifest.settings_fingerprint,
        second_settings.fingerprint()
    );
    drop(second);
    assert!(verify_capture_run(&root.join(first_id)).complete);
    assert!(verify_capture_run(&root.join(second_id)).complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn duplicate_final_paths_fail_without_mutating_published_bytes() {
    let root =
        std::env::temp_dir().join(format!("v2-dataset-duplicate-path-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let rows = vec![unavailable_record()];
    let mut continuity = SequenceCursor::default();
    write_segment(
        SegmentWriteRequest {
            root: &root,
            capture_run_id: "run-test",
            id: 1,
            settings_identity: (7, 9),
            rows: &rows,
            incomplete: None,
        },
        &mut continuity,
    )
    .unwrap();
    let parquet = root.join("segment-00000000000000000001.parquet");
    let manifest = root.join("segment-00000000000000000001.manifest.json");
    let parquet_before = fs::read(&parquet).unwrap();
    let manifest_before = fs::read(&manifest).unwrap();

    assert!(
        write_segment(
            SegmentWriteRequest {
                root: &root,
                capture_run_id: "run-test",
                id: 1,
                settings_identity: (7, 9),
                rows: &rows,
                incomplete: None,
            },
            &mut continuity,
        )
        .is_err()
    );
    assert_eq!(parquet_before, fs::read(parquet).unwrap());
    assert_eq!(manifest_before, fs::read(manifest).unwrap());
    assert!(
        !root
            .join("segment-00000000000000000001.parquet.partial")
            .exists()
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn failed_publication_retains_rows_and_continuity_until_retry_succeeds() {
    let root =
        std::env::temp_dir().join(format!("v2-dataset-storage-retry-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let mut segment = SegmentBuffer::new(2, 7, 9);
    let mut row = unavailable_record();
    row.sequence_first = 10;
    row.sequence = 10;
    row.source = "binance-futures".to_owned();
    row.instrument = "BTCUSDT".to_owned();
    row.event_family = "trade".to_owned();
    segment.rows.push(row);
    segment.oldest_handoff = Some(Instant::now());
    let status = Mutex::new(WorkerStatus::new());
    let drops = AtomicU64::new(0);
    let blocker = root.join("segment-00000000000000000001.manifest.json");
    fs::write(&blocker, b"occupied").unwrap();

    flush_rows(&root, "run-test", &mut segment, &status, 8, &drops);
    assert_eq!(segment.rows.len(), 1);
    assert_eq!(segment.next_id, 1);
    assert!(status.lock().unwrap().last_error.is_some());

    fs::remove_file(blocker).unwrap();
    flush_rows(&root, "run-test", &mut segment, &status, 8, &drops);
    assert!(segment.rows.is_empty());
    assert_eq!(segment.next_id, 2);
    let manifest: SegmentManifest = serde_json::from_slice(
        &fs::read(root.join("segment-00000000000000000001.manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest.row_count, 1);
    assert!(manifest.complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn final_directory_sync_failure_quarantines_manifest_and_retries_in_process() {
    let root = std::env::temp_dir().join(format!(
        "v2-dataset-final-sync-retry-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let mut segment = SegmentBuffer::new(2, 7, 9);
    segment.rows.push(unavailable_record());
    segment.oldest_handoff = Some(Instant::now());
    let status = Mutex::new(WorkerStatus::new());
    let drops = AtomicU64::new(0);

    fail_next_final_directory_sync(&root);
    flush_rows(&root, "run-test", &mut segment, &status, 8, &drops);
    assert_eq!(segment.rows.len(), 1);
    assert_eq!(segment.next_id, 1);
    assert!(
        !root
            .join("segment-00000000000000000001.manifest.json")
            .exists()
    );

    flush_rows(&root, "run-test", &mut segment, &status, 8, &drops);
    assert!(segment.rows.is_empty());
    assert_eq!(segment.next_id, 2);
    assert!(
        root.join("segment-00000000000000000001.manifest.json")
            .is_file()
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn failed_segment_publication_cannot_advance_the_committed_sequence_cursor() {
    let root = std::env::temp_dir().join(format!(
        "v2-dataset-continuity-rollback-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let grid = InstrumentGrid::decimal_atoms();
    let snapshot = DatasetRecord::from_market_event(&MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100", "1").unwrap()],
        asks: vec![grid.parse_exact_level("101", "1").unwrap()],
        exchange_time_us: 100,
        received_time_us: 100,
    }));
    let delta = |final_update_id| {
        DatasetRecord::from_market_event(&MarketEvent::Depth(DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 99,
            final_update_id,
            previous_final_update_id: Some(80),
            source_generation: 1,
            grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: final_update_id,
            received_time_us: final_update_id,
        }))
    };
    let mut continuity = SequenceCursor::default();
    write_segment(
        SegmentWriteRequest {
            root: &root,
            capture_run_id: "run-test",
            id: 1,
            settings_identity: (1, 2),
            rows: &[snapshot],
            incomplete: None,
        },
        &mut continuity,
    )
    .unwrap();
    assert!(
        write_segment(
            SegmentWriteRequest {
                root: &root,
                capture_run_id: "run-test",
                id: 1,
                settings_identity: (1, 2),
                rows: &[delta(200)],
                incomplete: None,
            },
            &mut continuity,
        )
        .is_err()
    );
    let result = write_segment(
        SegmentWriteRequest {
            root: &root,
            capture_run_id: "run-test",
            id: 2,
            settings_identity: (1, 2),
            rows: &[delta(101)],
            incomplete: None,
        },
        &mut continuity,
    )
    .unwrap();
    assert_eq!(result.manifest.sequence_gaps, 0);
    assert!(result.manifest.complete);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn verifier_rejects_partial_manifest_and_unsupported_current_schema() {
    let partial_root = std::env::temp_dir().join(format!(
        "v2-dataset-partial-manifest-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&partial_root);
    fs::create_dir_all(&partial_root).unwrap();
    fs::write(
        partial_root.join("segment-00000000000000000001.manifest.json.partial"),
        b"{}",
    )
    .unwrap();
    let partial = verify_capture_run(&partial_root);
    assert!(!partial.complete);
    assert!(
        partial
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("capture completion marker"))
    );

    let (shared, root) = recorder_settings("unsupported-schema", 1);
    let recorder = AsyncDatasetRecorder::start(shared, root.clone()).unwrap();
    recorder.try_record(unavailable_record());
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);
    let manifest_path = run_root.join("segment-00000000000000000001.manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["schema_version"] = serde_json::json!(999);
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    rewrite_completion_marker(&run_root);
    let unsupported = verify_capture_run(&run_root);
    assert!(!unsupported.complete);
    assert_eq!(
        unsupported.reason.as_deref(),
        Some("unsupported dataset schema")
    );
    let _ = fs::remove_dir_all(partial_root);
    let _ = fs::remove_dir_all(root);
}
