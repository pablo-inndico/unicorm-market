use std::sync::Arc;

use super::*;
use crate::evidence_pipeline_overflow::consume_lineage_overflows;
use crate::evidence_pipeline_worker::{new_publication, process_loss};
use crate::evidence_recorder::{ensure_recorder, publish_recorder_error, replace_recorder};
use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord};
use v2_runtime_core::{
    BookDepth, BookValidity, MarketEvidenceStage, SettingsCandidate, SettingsPort,
};

fn work_item(settings: SharedSettingsSnapshot) -> EvidenceWorkItem {
    EvidenceWorkItem {
        event: MarketEvent::Depth(v2_runtime_core::DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 1,
            final_update_id: 1,
            previous_final_update_id: Some(0),
            source_generation: 1,
            grid: v2_runtime_core::InstrumentGrid::decimal_atoms(),
            bids: vec![],
            asks: vec![],
            exchange_time_us: 1,
            received_time_us: 2,
        }),
        market: MarketStateSnapshot {
            symbol: "BTCUSDT".to_owned(),
            depth: BookDepth::L5,
            validity: BookValidity::Valid,
            last_update_id: 1,
            last_exchange_time_us: 1,
            bids: vec![].into(),
            asks: vec![].into(),
            gap_count: 0,
            update_count: 1,
            ..MarketStateSnapshot::default()
        },
        context: v2_runtime_core::ContextAggregator::from_settings(Some(Arc::clone(&settings)))
            .snapshot(),
        settings,
    }
}

fn context_observation(item: &EvidenceWorkItem, observed_at_us: u64) -> MarketObservationSnapshot {
    MarketObservationSnapshot {
        kind: v2_runtime_core::MarketObservationKind::Cadence,
        observed_at_us,
        source_timestamp_us: item.market.last_exchange_time_us,
        market: item.market.clone(),
        context: item.context.clone(),
        last_trade_price: None,
        mark_price: None,
        reference_window_us: item.settings.operation_profile().policy.fast_window_us,
        visible_depth: item.settings.candidate().book_depth.levels(),
    }
}

fn settings() -> SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = false;
    port.apply(candidate).unwrap()
}

#[test]
fn work_item_preserves_exact_settings_allocation() {
    let shared = settings();
    let item = work_item(Arc::clone(&shared));
    assert!(Arc::ptr_eq(&item.settings, &shared));
}

#[test]
fn default_dataset_root_is_anchored_to_the_v2_workspace() {
    if std::env::var_os("V2_DATASET_PATH").is_some() {
        return;
    }
    let root = dataset_root_from_environment();
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .unwrap();
    assert_eq!(root, workspace.join(".runtime/datasets/market-evidence"));
    assert!(root.is_absolute());
}

#[test]
fn saturated_evidence_bypass_drops_work_without_exceeding_its_bound() {
    let item = work_item(settings());
    let pipeline = EvidencePipeline::start(1);
    let started = std::time::Instant::now();
    for _ in 0..50_000 {
        pipeline.try_publish(item.clone());
    }
    let elapsed = started.elapsed();

    let status = pipeline.status();
    assert_eq!(status.queue.capacity, 1);
    assert!(status.queue.depth <= 1);
    assert!(status.queue.high_water_mark <= 1);
    assert!(status.queue.drops > 0);
    eprintln!(
        "evidence_handoff_benchmark iterations=50000 elapsed_us={} ns_per_event={} high_water={} drops={}",
        elapsed.as_micros(),
        elapsed.as_nanos() / 50_000,
        status.queue.high_water_mark,
        status.queue.drops,
    );

    for _ in 0..1_000 {
        if pipeline.status().queue.depth == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    pipeline.try_publish(item);
    for _ in 0..1_000 {
        if pipeline.status().snapshot.executed_flow.quality.loss_count > 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("handoff loss was not propagated into evidence authority");
}

#[test]
fn context_tick_cannot_consume_handoff_loss_without_revoking_authority() {
    let item = work_item(settings());
    let pipeline = EvidencePipeline::start(1);
    for _ in 0..50_000 {
        pipeline.try_publish(item.clone());
    }
    assert!(pipeline.status().queue.drops > 0);
    for _ in 0..1_000 {
        if pipeline.status().queue.depth == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    pipeline.try_publish_context(context_observation(&item, 10), Arc::clone(&item.settings));
    for _ in 0..1_000 {
        let snapshot = pipeline.status().snapshot;
        if snapshot.executed_flow.quality.loss_count > 0 {
            assert_eq!(
                snapshot.executed_flow.authority,
                v2_runtime_core::EvidenceAuthority::Unavailable
            );
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("context tick consumed queue loss without revoking evidence");
}

#[test]
fn attributed_loss_is_applied_once_with_its_source_range() {
    let item = work_item(settings());
    let pipeline = EvidencePipeline::start(8);
    pipeline.try_publish_loss(EvidenceLossWorkItem {
        attribution: v2_market_dataset::DatasetLossAttribution {
            stage: "canonical-depth".to_owned(),
            source: "binance-public-futures".to_owned(),
            instrument: "BTCUSDT".to_owned(),
            event_family: "depth".to_owned(),
            source_generation: 4,
            first_sequence: 101,
            final_sequence: 105,
            previous_sequence: Some(100),
            count: 1,
            observed_at_us: 10,
            source_revision: item.settings.revision(),
            source_fingerprint: item.settings.fingerprint(),
        },
        context: item.context,
        settings: item.settings,
    });
    for _ in 0..1_000 {
        let snapshot = pipeline.status().snapshot;
        if snapshot.executed_flow.quality.loss_count > 0 {
            assert_eq!(snapshot.executed_flow.quality.loss_count, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("attributed loss was not applied");
}

#[test]
fn multiple_exact_losses_use_the_independent_bounded_loss_lane() {
    let item = work_item(settings());
    let context = item.context.clone();
    let settings = item.settings.clone();
    let pipeline = EvidencePipeline::start(1);
    for (generation, first, last, previous) in [(4, 101, 105, 100), (5, 201, 203, 200)] {
        pipeline.try_publish_loss(EvidenceLossWorkItem {
            attribution: v2_market_dataset::DatasetLossAttribution {
                stage: "canonical-depth".to_owned(),
                source: "binance-public-futures".to_owned(),
                instrument: "BTCUSDT".to_owned(),
                event_family: "depth".to_owned(),
                source_generation: generation,
                first_sequence: first,
                final_sequence: last,
                previous_sequence: Some(previous),
                count: 1,
                observed_at_us: last,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
            },
            context: context.clone(),
            settings: settings.clone(),
        });
    }
    for _ in 0..1_000 {
        if pipeline.status().snapshot.executed_flow.quality.loss_count == 2 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("independent loss lane did not preserve both exact boundaries");
}

#[test]
fn dropped_market_item_builds_exact_loss_identity() {
    let queued = crate::evidence_loss::loss_from_market_drop(work_item(settings()));
    let loss = queued.item.attribution;
    assert_eq!(loss.source_generation, 1);
    assert_eq!(loss.first_sequence, 1);
    assert_eq!(loss.final_sequence, 1);
    assert_eq!(loss.previous_sequence, Some(0));
    assert_eq!(loss.source, "binance-futures-depth");
    assert_eq!(loss.event_family, "depth");
}

#[test]
fn evidence_ready_latency_is_measured_from_bounded_handoff() {
    let pipeline = EvidencePipeline::start(8);
    pipeline.try_publish(work_item(settings()));

    let mut status = pipeline.status();
    for _ in 0..100 {
        if status.processing_latency.count > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        status = pipeline.status();
    }
    assert_eq!(status.processing_latency.count, 1);
    assert!(status.processing_latency.current_us.is_some());
}

#[test]
fn settings_reapply_rotates_an_attributed_segment_without_breaking_replay() {
    let port = SettingsPort::new();
    let first = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let second = port.apply(SettingsCandidate::minimal("ETHUSDT")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-evidence-settings-reapply-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let mut recorder = None;

    replace_recorder(&mut recorder, Arc::clone(&first), &root).unwrap();
    recorder
        .as_ref()
        .unwrap()
        .try_record(DatasetRecord::from_evidence(
            &EvidenceSnapshot::unavailable(),
        ));
    recorder.as_ref().unwrap().flush().unwrap();
    let first_id = recorder.as_ref().unwrap().status().capture_run_id;
    replace_recorder(&mut recorder, Arc::clone(&second), &root).unwrap();
    let second_recorder = recorder
        .as_ref()
        .expect("new settings must retain recording");
    let second_id = second_recorder.status().capture_run_id;

    assert_eq!(first_id, second_id);
    assert_eq!(
        second_recorder.settings_snapshot().unwrap().revision(),
        second.revision()
    );
    second_recorder.try_record(DatasetRecord::from_evidence(
        &EvidenceSnapshot::unavailable(),
    ));
    second_recorder.flush().unwrap();
    let run_root = root.join(&first_id);
    let first_manifest: v2_market_dataset::SegmentManifest = serde_json::from_slice(
        &std::fs::read(run_root.join("segment-00000000000000000001.manifest.json")).unwrap(),
    )
    .unwrap();
    let second_manifest: v2_market_dataset::SegmentManifest = serde_json::from_slice(
        &std::fs::read(run_root.join("segment-00000000000000000002.manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(first_manifest.settings_revision, first.revision());
    assert_eq!(second_manifest.settings_revision, second.revision());
    assert!(!run_root.join("run.complete.json").exists());
    drop(recorder);
    assert!(run_root.join("run.complete.json").is_file());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn recorder_startup_failure_is_returned_and_published_instead_of_swallowed() {
    let port = SettingsPort::new();
    let shared = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-evidence-recorder-start-failure-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let mut first_stage = MarketEvidenceStage::from_settings(None);
    let mut first_recorder = None;
    ensure_recorder(&mut first_stage, &mut first_recorder, &shared, &root).unwrap();

    let mut second_stage = MarketEvidenceStage::from_settings(None);
    let mut second_recorder = None;
    let error = ensure_recorder(&mut second_stage, &mut second_recorder, &shared, &root)
        .expect_err("second live writer must fail");
    let status = new_publication(Arc::new(RwLock::new(empty_recorder_status())));
    publish_recorder_error(&status, error.clone());

    assert!(error.contains("live writer"));
    let published = status.read().unwrap();
    assert_eq!(published.last_error.as_deref(), Some(error.as_str()));
    assert!(!published.manifest_complete);
    drop(first_recorder);
    ensure_recorder(&mut second_stage, &mut second_recorder, &shared, &root)
        .expect("transient recorder startup failure must retry without new settings");
    assert!(second_recorder.is_some());
    drop(second_recorder);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn exact_loss_survives_transient_recorder_startup_failure() {
    let port = SettingsPort::new();
    let shared = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-evidence-loss-start-retry-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let mut lease_stage = MarketEvidenceStage::from_settings(None);
    let mut lease_recorder = None;
    ensure_recorder(&mut lease_stage, &mut lease_recorder, &shared, &root).unwrap();

    let context = work_item(Arc::clone(&shared)).context;
    let queued = QueuedLossWorkItem {
        item: EvidenceLossWorkItem {
            attribution: v2_market_dataset::DatasetLossAttribution {
                stage: "canonical-depth".to_owned(),
                source: "binance-public-futures".to_owned(),
                instrument: "BTCUSDT".to_owned(),
                event_family: "depth".to_owned(),
                source_generation: 7,
                first_sequence: 701,
                final_sequence: 705,
                previous_sequence: Some(700),
                count: 1,
                observed_at_us: 10,
                source_revision: shared.revision(),
                source_fingerprint: shared.fingerprint(),
            },
            context,
            settings: Arc::clone(&shared),
        },
        handed_off_at: Instant::now(),
        applied: false,
    };
    let mut stage = MarketEvidenceStage::from_settings(None);
    let mut recorder = None;
    let status = new_publication(Arc::new(RwLock::new(empty_recorder_status())));
    let overflows = AtomicU64::new(0);
    let mut applied_overflows = 0;
    let mut recorded_overflows = 0;

    let pending = process_loss(
        queued,
        &mut stage,
        &mut recorder,
        &root,
        &status,
        &overflows,
        &mut applied_overflows,
        &mut recorded_overflows,
    )
    .expect_err("writer lease must defer the exact loss");
    assert!(pending.applied);
    assert_eq!(stage.snapshot().executed_flow.quality.loss_count, 1);
    drop(lease_recorder);

    let retried = process_loss(
        *pending,
        &mut stage,
        &mut recorder,
        &root,
        &status,
        &overflows,
        &mut applied_overflows,
        &mut recorded_overflows,
    );
    assert!(retried.is_ok(), "exact loss must retry after lease release");
    let active = recorder.as_ref().unwrap();
    active.flush().unwrap();
    let run_root = root.join(&active.status().capture_run_id);
    drop(recorder);
    let manifest: v2_market_dataset::SegmentManifest = serde_json::from_slice(
        &std::fs::read(run_root.join("segment-00000000000000000001.manifest.json")).unwrap(),
    )
    .unwrap();
    assert!(manifest.loss_ranges.iter().any(|loss| {
        loss.source_generation == 7 && loss.after_sequence == 701 && loss.before_sequence == 705
    }));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn overflow_watermark_waits_for_exact_recorder_admission_without_double_applying() {
    let port = SettingsPort::new();
    let shared = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-evidence-overflow-admission-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let mut stage = MarketEvidenceStage::from_settings(Some(Arc::clone(&shared)));
    let overflows = AtomicU64::new(3);
    let mut applied = 0;
    let mut recorded = 0;

    assert!(!consume_lineage_overflows(
        &mut stage,
        None,
        &shared,
        10,
        &overflows,
        &mut applied,
        &mut recorded,
    ));
    assert_eq!(applied, 3);
    assert_eq!(recorded, 0);
    assert_eq!(stage.snapshot().executed_flow.quality.loss_count, 3);

    let recorder = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    assert!(consume_lineage_overflows(
        &mut stage,
        Some(&recorder),
        &shared,
        10,
        &overflows,
        &mut applied,
        &mut recorded,
    ));
    assert_eq!(applied, 3);
    assert_eq!(recorded, 3);
    assert_eq!(stage.snapshot().executed_flow.quality.loss_count, 3);
    recorder.flush().unwrap();
    let run_root = root.join(&recorder.status().capture_run_id);
    drop(recorder);
    let manifest: v2_market_dataset::SegmentManifest = serde_json::from_slice(
        &std::fs::read(run_root.join("segment-00000000000000000001.manifest.json")).unwrap(),
    )
    .unwrap();
    assert!(
        manifest
            .loss_ranges
            .iter()
            .any(|loss| { loss.stage == "evidence-loss-lineage-overflow" && loss.count == 3 })
    );
    let _ = std::fs::remove_dir_all(root);
}
