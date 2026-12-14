//! Optional capture batching: actual deployment config, physical files and replay.
#[path = "../../../market-dataset/examples/rpi_recorder_service/fixture.rs"]
mod input;
use super::recorder_config;
use std::{
    fs,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use v2_market_dataset::{
    BaseCaptureRunId, RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthRecord,
    RpiDepthRecorder, RpiDepthRecorderAdmission as Admission, RpiDepthWriterProbe,
    RpiDepthWriterStage as Stage, decode_rpi_depth_segment, encode_rpi_depth_segment,
    read_rpi_depth_capture, replay_rpi_depth_records,
};
use v2_market_observation::RpiDepthObservation;

fn cohort(inputs: &input::Inputs) -> Vec<RpiDepthRecord> {
    let mut rows = vec![inputs.generation()];
    rows.extend(inputs.pair(0, 0));
    for n in 1..=60 {
        rows.extend(inputs.pair(n, n));
    }
    rows
}

#[test]
fn configured_segment_packs_sixty_updates_without_losing_order_or_provenance() {
    let settings = input::settings();
    let rows = cohort(&input::Inputs::new(&settings));
    let config = recorder_config(&settings);
    let legacy = input::config(&settings);
    assert!(encode_rpi_depth_segment(&rows, legacy.segment_max_bytes).is_err());
    let encoded = encode_rpi_depth_segment(&rows, config.segment_max_bytes);
    println!(
        "RPI_BATCH_PACK_ATTEMPT rows={} selected_limit={} encoding_error={:?}",
        rows.len(),
        config.segment_max_bytes,
        encoded.as_ref().err()
    );
    assert!(
        encoded.is_ok(),
        "selected batching policy must fit sixty full L1000 updates and their quality records in one segment"
    );
    let encoded = encoded.unwrap();
    assert!(encoded.len() > legacy.segment_max_bytes && encoded.len() <= config.segment_max_bytes);
    assert_eq!(
        decode_rpi_depth_segment(&encoded, config.segment_max_bytes).unwrap(),
        rows
    );
    assert_eq!(
        (
            config.byte_capacity,
            config.item_capacity,
            config.retention_segments
        ),
        (8 * 1024 * 1024, 512, 2)
    );
    let replay = replay_rpi_depth_records(&rows, 1000).unwrap();
    assert_eq!(
        (
            replay.generation_transitions,
            replay.applied_observations,
            replay.quality_records
        ),
        (1, 61, 61)
    );
    let book = replay.book.unwrap();
    assert_eq!(
        (
            book.last_update_id,
            book.apply_ordinal,
            book.retained_bid_levels,
            book.retained_ask_levels
        ),
        (160, 60, 1000, 1000)
    );
    println!(
        "RPI_BATCH_PACK rows={} bytes={} legacy_limit={} selected_limit={} total_budget={}",
        rows.len(),
        encoded.len(),
        legacy.segment_max_bytes,
        config.segment_max_bytes,
        config.byte_capacity
    );
}

fn drain_open(recorder: &RpiDepthRecorder, rows: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let p = recorder.pressure();
        if p.records == rows && p.depth == 0 && p.retained_bytes == 0 {
            return true;
        }
        if !p.available {
            return false;
        }
        thread::sleep(Duration::from_micros(100));
    }
    false
}

fn joined_counts(probe: &RpiDepthWriterProbe, expected: u64) {
    let snapshot = probe.snapshot(); // Actual recorder.close() supplies finality.
    assert!(!snapshot.invalid && snapshot.attached_workers == 1);
    assert!(
        snapshot
            .stages
            .iter()
            .all(|s| s.failed == 0 && s.started == s.succeeded && s.inflight == Some(0))
    );
    for stage in [Stage::Segment, Stage::DataSync, Stage::ManifestSync] {
        assert_eq!(snapshot.stages[stage as usize].succeeded, expected);
    }
    assert_eq!(snapshot.stages[Stage::CompletionSync as usize].succeeded, 1);
}

fn retained_content(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    base: &BaseCaptureRunId,
    limit: usize,
    segments: usize,
) -> u64 {
    let family =
        RpiDepthRecorder::family_root(root, settings.revision(), settings.fingerprint(), base);
    let runs: Vec<_> = fs::read_dir(family)
        .unwrap()
        .map(Result::unwrap)
        .filter(|v| v.path().is_dir())
        .collect();
    assert_eq!(runs.len(), 1);
    let sizes: Vec<_> = fs::read_dir(runs[0].path())
        .unwrap()
        .map(Result::unwrap)
        .filter(|v| v.path().extension().is_some_and(|s| s == "rpi"))
        .map(|v| v.metadata().unwrap().len())
        .collect();
    assert_eq!(sizes.len(), segments);
    assert!(sizes.iter().all(|n| *n <= limit as u64));
    let bytes: u64 = sizes.iter().sum();
    assert!(bytes <= (segments * limit) as u64);
    bytes
}

#[test]
#[ignore = "explicit isolated process/root; installs the writer probe once"]
fn configured_batch_publishes_one_native_segment_with_matched_syncs() {
    let root = input::OwnedRoot::create();
    let settings = input::settings();
    let rows = cohort(&input::Inputs::new(&settings));
    let offered = rows.clone(); // Producer fixtures prepared outside admission timing.
    let config = recorder_config(&settings);
    let probe = RpiDepthWriterProbe::install(root.0.clone(), settings.clone()).unwrap();
    assert!(Arc::ptr_eq(probe.settings_snapshot(), &settings));
    let base = BaseCaptureRunId::new("native-batch").unwrap();
    let recorder =
        RpiDepthRecorder::start(root.0.clone(), settings.clone(), base.clone(), config).unwrap();
    let admission = Instant::now();
    let mut accepted = 0;
    for row in offered {
        if recorder.try_record(row, settings.clone()) != Admission::Accepted {
            break;
        }
        accepted += 1;
    }
    let admission_us = admission.elapsed().as_micros();
    let drain = Instant::now();
    let drained = drain_open(&recorder, accepted);
    let drain_us = drain.elapsed().as_micros();
    let pressure = recorder.pressure();
    println!(
        "RPI_NATIVE_BATCH_PRECLOSE admission_us={admission_us} accepted={accepted} drained={drained} drain_us={drain_us} pressure={pressure:?}"
    );
    let close = Instant::now();
    recorder.close().unwrap();
    let close_us = close.elapsed().as_micros();
    let capture =
        read_rpi_depth_capture(&root.0, &base, settings.revision(), settings.fingerprint())
            .unwrap();
    assert_eq!(accepted, rows.len() as u64);
    assert!(drained && pressure.depth == 0 && pressure.retained_bytes == 0);
    assert!(
        admission_us < 100_000,
        "slow cohort cannot qualify the one-batch comparison; do not infer a unique internal defect"
    );
    assert_eq!(pressure.segments, 1);
    joined_counts(&probe, 1);
    assert_eq!(capture.records, rows);
    assert!(
        !capture.retention_truncated && capture.losses.is_empty() && capture.lineage_overflow == 0
    );
    assert_eq!(pressure.drops, 0);
    assert!(pressure.byte_high_water + config.segment_max_bytes <= config.byte_capacity);
    let bytes = retained_content(&root.0, &settings, &base, config.segment_max_bytes, 1);
    assert!(
        replay_rpi_depth_records(&capture.records, 1000)
            .unwrap()
            .book
            .is_some()
    );
    println!(
        "RPI_NATIVE_BATCH_RESULT rows={accepted} segments=1 data_sync=1 manifest_sync=1 retained_bytes={bytes} row_hwm={} fixed_buffer={} total_budget={} close_us={close_us} combined_qualified=false",
        pressure.byte_high_water, config.segment_max_bytes, config.byte_capacity
    );
}

fn generation(mut row: RpiDepthRecord, current: u64) -> RpiDepthRecord {
    match &mut row {
        RpiDepthRecord::Generation(v) => {
            v.identity.source_generation = current;
            v.previous_generation = current.checked_sub(1).filter(|n| *n > 0);
            v.reason = if current == 1 {
                RpiDepthGenerationReason::Started
            } else {
                RpiDepthGenerationReason::Recovery
            };
            if let RpiDepthGenerationMetadata::Exact { provenance, .. } = &mut v.metadata {
                provenance.source_generation = current;
            }
        }
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(v)) => {
            v.identity.source_generation = current;
            v.grid_provenance.as_mut().unwrap().source_generation = current;
        }
        RpiDepthRecord::Quality(v) => {
            v.identity.source_generation = current;
            v.quality.source_generation = current;
        }
        _ => unreachable!("generation fixture uses only header/snapshot/quality"),
    }
    row
}

#[test]
#[ignore = "explicit isolated process/root; installs the writer probe once"]
fn configured_batch_keeps_generation_flushes_and_exact_two_segment_retention() {
    let root = input::OwnedRoot::create();
    let settings = input::settings();
    let inputs = input::Inputs::new(&settings);
    let config = recorder_config(&settings);
    let mut rows = Vec::new();
    for n in 1..=3 {
        rows.push(generation(inputs.generation(), n));
        rows.extend(inputs.pair(0, 0).map(|r| generation(r, n)));
    }
    assert!(encode_rpi_depth_segment(&rows, config.segment_max_bytes).is_ok());
    assert!(
        replay_rpi_depth_records(&rows, 1000)
            .unwrap()
            .book
            .is_some()
    );
    let probe = RpiDepthWriterProbe::install(root.0.clone(), settings.clone()).unwrap();
    let base = BaseCaptureRunId::new("native-batch-generations").unwrap();
    let recorder =
        RpiDepthRecorder::start(root.0.clone(), settings.clone(), base.clone(), config).unwrap();
    let mut accepted = 0;
    for row in rows.clone() {
        if recorder.try_record(row, settings.clone()) != Admission::Accepted {
            break;
        }
        accepted += 1;
    }
    let drained = drain_open(&recorder, accepted);
    let pressure = recorder.pressure();
    println!(
        "RPI_BATCH_GENERATIONS_PRECLOSE accepted={accepted} drained={drained} pressure={pressure:?}"
    );
    recorder.close().unwrap();
    let capture =
        read_rpi_depth_capture(&root.0, &base, settings.revision(), settings.fingerprint())
            .unwrap();
    assert!(drained && accepted == rows.len() as u64);
    assert_eq!(
        (pressure.records, pressure.segments, capture.segment_count),
        (9, 3, 2)
    );
    joined_counts(&probe, 3);
    assert_eq!(capture.records, rows[3..]);
    assert!(
        capture.retention_truncated && capture.losses.is_empty() && capture.lineage_overflow == 0
    );
    assert!(
        replay_rpi_depth_records(&capture.records, 1000).is_err(),
        "Recovery-first retained history must not masquerade as a fresh complete generation"
    );
    let bytes = retained_content(&root.0, &settings, &base, config.segment_max_bytes, 2);
    assert!(pressure.byte_high_water + config.segment_max_bytes <= config.byte_capacity);
    println!(
        "RPI_BATCH_GENERATIONS_RESULT committed_rows=9 cumulative_segments=3 retained_rows=6 retained_segments=2 retained_bytes={bytes} combined_qualified=false"
    );
}
