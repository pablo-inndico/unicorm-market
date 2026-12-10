#![cfg(feature = "roadmap-5e")]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use sha2::{Digest, Sha256};

use v2_market_dataset::{
    BaseCaptureRunId, RpiDepthGenerationMetadata, RpiDepthGenerationReason,
    RpiDepthGenerationRecord, RpiDepthRecord, RpiDepthRecorder, RpiDepthRecorderAdmission,
    RpiDepthRecorderConfig, read_rpi_depth_capture,
};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthGridEndpoint, RpiDepthGridFilter,
    RpiDepthGridProvenance, RpiDepthObservation, RpiDepthSnapshot, SourceIdentity, SourceRoute,
    VenueId,
};
use v2_runtime_core::{
    ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots, SettingsCandidate, SettingsPort,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "v2-rpi-recorder-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    port.apply(candidate).unwrap()
}

fn base_id(value: &str) -> BaseCaptureRunId {
    BaseCaptureRunId::new(value).unwrap()
}

fn identity(settings: &v2_runtime_core::SharedSettingsSnapshot, generation: u64) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        generation,
        settings.revision(),
        settings.fingerprint(),
    )
}

fn snapshot(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
    levels: usize,
) -> RpiDepthRecord {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let side = |start: i64| {
        (0..levels)
            .map(|index| ExactBookLevel {
                price: PriceTicks(start + index as i64),
                quantity: QuantityLots(index as i64 + 1),
            })
            .collect::<Vec<_>>()
    };
    RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(RpiDepthSnapshot {
        identity: identity(settings, generation),
        last_update_id: generation * 100,
        event_time_us: generation * 1_000,
        transaction_time_us: generation * 1_000 - 10,
        transport_receive_time_us: generation * 1_000 + 10,
        admission_time_us: generation * 1_000 + 20,
        apply_ordinal: 0,
        grid,
        grid_provenance: Some(provenance(generation)),
        bids: side(1_000),
        asks: side(3_000),
        provider_hides_crossed_levels: true,
    }))
}

fn provenance(generation: u64) -> RpiDepthGridProvenance {
    RpiDepthGridProvenance {
        endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
        market_family: MarketFamily::UsdM,
        symbol: PairIdentity::new("BTCUSDT").unwrap(),
        price_filter: RpiDepthGridFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
        metadata_fetch_time_us: generation * 100,
        source_generation: generation,
    }
}

fn generation(settings: &v2_runtime_core::SharedSettingsSnapshot, current: u64) -> RpiDepthRecord {
    RpiDepthRecord::Generation(RpiDepthGenerationRecord {
        identity: identity(settings, current),
        previous_generation: current.checked_sub(1).filter(|value| *value > 0),
        transition_time_us: current * 1_000,
        reason: if current == 1 {
            RpiDepthGenerationReason::Started
        } else {
            RpiDepthGenerationReason::Recovery
        },
        metadata: RpiDepthGenerationMetadata::Exact {
            grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            provenance: provenance(current),
        },
    })
}

fn config(item_capacity: usize, byte_capacity: usize) -> RpiDepthRecorderConfig {
    RpiDepthRecorderConfig {
        item_capacity,
        byte_capacity,
        segment_max_bytes: 1_024,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    }
}

#[test]
fn recorder_flushes_incrementally_retains_complete_generations_and_links_exact_base() {
    let root = root("flush-retention");
    let settings = settings();
    let expected_base = base_id("base-rpi-retention");
    let recorder = RpiDepthRecorder::start(
        root.clone(),
        settings.clone(),
        expected_base.clone(),
        config(16, 8 * 1024 * 1024),
    )
    .unwrap();
    for current in 1..=4 {
        assert_eq!(
            recorder.try_record(generation(&settings, current), settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
        assert_eq!(
            recorder.try_record(snapshot(&settings, current, 24), settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    recorder.close().unwrap();

    let capture = read_rpi_depth_capture(
        &root,
        &expected_base,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    assert_eq!(capture.base_capture_run_id, expected_base);
    assert_eq!(capture.segment_count, 2);
    assert!(capture.retention_truncated);
    assert!(capture.records.iter().any(|record| {
        matches!(record, RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(value)) if value.identity.source_generation == 4)
    }));

    let wrong_base = base_id("base-rpi-wrong");
    let source = RpiDepthRecorder::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &expected_base,
    );
    let target = RpiDepthRecorder::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &wrong_base,
    );
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::rename(source, &target).unwrap();
    assert!(
        read_rpi_depth_capture(
            &root,
            &wrong_base,
            settings.revision(),
            settings.fingerprint(),
        )
        .unwrap_err()
        .contains("base capture")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recorder_accounts_dynamic_bytes_and_persists_exact_recorder_loss() {
    let root = root("byte-loss");
    let settings = settings();
    let base = base_id("base-rpi-byte-loss");
    let config = config(2, 1536);
    let recorder =
        RpiDepthRecorder::start(root.clone(), settings.clone(), base.clone(), config).unwrap();
    assert_eq!(
        recorder.try_record(snapshot(&settings, 1, 100), settings.clone()),
        RpiDepthRecorderAdmission::Full
    );
    let status = recorder.status();
    assert_eq!(status.depth, 0);
    assert_eq!(status.retained_bytes, 0);
    assert_eq!(status.drops, 1);
    recorder.close().unwrap();

    let capture =
        read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint()).unwrap();
    assert_eq!(capture.losses.len(), 1);
    assert_eq!(capture.losses[0].source_generation, 1);
    assert_eq!(capture.losses[0].snapshot_update_id, Some(100));
    assert_eq!(capture.losses[0].transport_receive_time_us, 1_010);
    assert_eq!(capture.losses[0].admission_time_us, 1_020);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn incomplete_run_fails_closed_without_affecting_another_base_namespace() {
    let root = root("incomplete");
    let settings = settings();
    let base = base_id("base-rpi-incomplete");
    let run_root =
        RpiDepthRecorder::family_root(&root, settings.revision(), settings.fingerprint(), &base)
            .join("run-incomplete");
    fs::create_dir_all(&run_root).unwrap();
    fs::write(
        run_root.join("segment-00000000000000000001.rpi"),
        b"partial",
    )
    .unwrap();
    assert!(
        read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint(),)
            .unwrap_err()
            .contains("incomplete")
    );
    let other = read_rpi_depth_capture(
        &root,
        &base_id("base-rpi-other"),
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    assert!(other.records.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reader_rejects_checksum_valid_semantically_impossible_payload() {
    let root = root("semantic-corruption");
    let settings = settings();
    let base = base_id("base-rpi-semantic-corruption");
    let recorder = RpiDepthRecorder::start(
        root.clone(),
        settings.clone(),
        base.clone(),
        config(4, 8 * 1024 * 1024),
    )
    .unwrap();
    let mut record = snapshot(&settings, 1, 1);
    let RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(value)) = &mut record else {
        unreachable!();
    };
    value.bids[0].quantity = QuantityLots(12_345);
    assert_eq!(
        recorder.try_record(record, settings.clone()),
        RpiDepthRecorderAdmission::Accepted
    );
    recorder.close().unwrap();

    let family =
        RpiDepthRecorder::family_root(&root, settings.revision(), settings.fingerprint(), &base);
    let run = only_child(&family);
    let data = run.join("segment-00000000000000000001.rpi");
    let manifest_path = run.join("segment-00000000000000000001.manifest.json");
    let completion_path = run.join("COMPLETE.json");
    let mut bytes = fs::read(&data).unwrap();
    let marker = 12_345_i64.to_le_bytes();
    let offset = bytes
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("unique quantity marker");
    bytes[offset..offset + marker.len()].copy_from_slice(&0_i64.to_le_bytes());
    fs::write(&data, &bytes).unwrap();

    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["checksum_sha256"] =
        serde_json::Value::String(format!("{:x}", Sha256::digest(&bytes)));
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(&manifest_path, &manifest_bytes).unwrap();
    let manifest_hash = format!("{:x}", Sha256::digest(&manifest_bytes));
    let mut completion: serde_json::Value =
        serde_json::from_slice(&fs::read(&completion_path).unwrap()).unwrap();
    completion["manifest_root_sha256"] =
        serde_json::Value::String(format!("{:x}", Sha256::digest(manifest_hash.as_bytes())));
    fs::write(&completion_path, serde_json::to_vec(&completion).unwrap()).unwrap();

    let error = read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint())
        .unwrap_err();
    assert!(error.contains("invalid RPI observation payload"), "{error}");
    fs::remove_dir_all(root).unwrap();
}

fn only_child(root: &std::path::Path) -> PathBuf {
    let values = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    assert_eq!(values.len(), 1);
    values.into_iter().next().unwrap()
}
