use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use v2_market_data_binance::{AdapterConfig, BinancePublicAdapter};
use v2_market_dataset::{
    AsyncDatasetRecorder, DATASET_SCHEMA_VERSION, DatasetRecord, SegmentManifest,
    verify_capture_run,
};
use v2_runtime_core::{
    BookDepth, MarketApplyOutcome, MarketEvent, MarketEvidenceStage, SessionRuntime,
    SettingsCandidate, SettingsPort,
};

use crate::now_us;

#[test]
#[ignore = "requires credential-free Binance public network access"]
fn credential_free_live_depth_writes_replayable_schema_three() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.book_depth = BookDepth::L20;
    candidate.dataset_policy.queue_capacity = 8_192;
    candidate.dataset_policy.segment_rows = 512;
    let shared = settings.apply(candidate).unwrap();
    let mut runtime = SessionRuntime::new(settings, 256);
    runtime.apply_settings_snapshot(Arc::clone(&shared));
    let mut evidence = MarketEvidenceStage::from_settings(Some(Arc::clone(&shared)));
    let root = std::env::temp_dir().join(format!(
        "v2-live-schema3-{}-{}",
        std::process::id(),
        now_us()
    ));
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&shared), root.clone()).unwrap();
    let mut config = AdapterConfig::btcusdt();
    config.channel_capacity = 512;
    config.source_revision = shared.revision();
    config.source_fingerprint = shared.fingerprint();
    let mut adapter = BinancePublicAdapter::start(config).unwrap();

    let started = Instant::now();
    let deadline = started + Duration::from_secs(20);
    let mut snapshots = 0_u64;
    let mut deltas = 0_u64;
    let mut deepest = 0_usize;
    let mut cadence_samples = 0_u64;
    let mut last_sample_index = None;
    let mut next_tick = now_us();
    while Instant::now() < deadline {
        if let Some(event) = adapter.poll().unwrap() {
            if runtime.accept_market_input(&event).unwrap() == MarketApplyOutcome::Accepted {
                snapshots += u64::from(matches!(event, MarketEvent::DepthSnapshot(_)));
                deltas += u64::from(matches!(event, MarketEvent::Depth(_)));
                let market = runtime.market_snapshot();
                deepest = deepest.max(market.retained_bid_levels.min(market.retained_ask_levels));
                let context = runtime.context_snapshot();
                evidence.apply(&event, &market, &context);
                recorder.try_record(DatasetRecord::from_attributed_market_event(&event, &shared));
                recorder.try_record(DatasetRecord::from_replayable_evidence(
                    evidence.snapshot(),
                    evidence.replay_policy(),
                    &context,
                ));
            }
        }
        let current = now_us();
        if current >= next_tick && runtime.sample_context_at(current) {
            let observation = runtime.market_observation().unwrap();
            let sample_index = observation.context.last_sample_index.unwrap();
            if let Some(previous) = last_sample_index {
                assert!(sample_index > previous);
            }
            last_sample_index = Some(sample_index);
            cadence_samples += 1;
            evidence.refresh_context(current, &observation.context);
            recorder.try_record(DatasetRecord::from_context(&observation));
            recorder.try_record(DatasetRecord::from_context_evidence(
                evidence.snapshot(),
                evidence.replay_policy(),
                &observation.context,
            ));
            next_tick =
                current.saturating_add(shared.operation_profile().policy.decision_cadence_us);
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    recorder.flush().unwrap();
    let recorder_status = recorder.status();
    let adapter_status = adapter.status();
    let market = runtime.market_snapshot();
    let run_root = root.join(&recorder_status.capture_run_id);
    adapter.stop();
    drop(adapter);
    drop(recorder);

    assert!(snapshots >= 1, "no live depth snapshot");
    assert!(deltas >= 10, "insufficient sustained live depth deltas");
    assert!(deepest >= 100, "live snapshot did not retain deep coverage");
    assert!(
        cadence_samples >= 3,
        "cadence did not progress monotonically"
    );
    assert!(adapter_status.last_first_update_id > 0);
    assert!(adapter_status.last_sequence >= adapter_status.last_first_update_id);
    assert!(adapter_status.last_previous_final_update_id > 0);
    assert_eq!(
        adapter_status.loss_boundaries, 0,
        "unexpected live loss: {adapter_status:?}"
    );
    assert_eq!(
        adapter_status.drops, 0,
        "adapter status: {adapter_status:?}"
    );
    assert!(
        now_us().saturating_sub(market.last_receive_time_us) < 3_000_000,
        "stale final market state; adapter status: {adapter_status:?}"
    );
    assert_eq!(recorder_status.queue.drops, 0);
    let integrity = verify_capture_run(&run_root);
    assert!(integrity.complete, "{:?}", integrity.reason);
    let manifest_path = fs::read_dir(&run_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .unwrap();
    let manifest: SegmentManifest =
        serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.schema_version, DATASET_SCHEMA_VERSION);
    eprintln!(
        "live_schema3 snapshots={snapshots} deltas={deltas} deepest={deepest} cadence={cadence_samples} rows={} segments={}",
        integrity.verified_rows, integrity.verified_segments
    );
    let _ = fs::remove_dir_all(root);
}
