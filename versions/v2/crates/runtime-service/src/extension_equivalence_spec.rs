use std::fs;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

use super::*;
use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord, verify_capture_run};
use v2_runtime_core::{
    BookApplyOutcome, BookDepth, DepthDelta, DepthSnapshot, InstrumentGrid, LocalOrderBook,
    MarketApplyOutcome, MarketEvent, MarketEvidenceStage, MarketObservationKind,
    MarketObservationSnapshot, MarketVisualSnapshot, NormalizedEvent, SettingsRepository,
    SharedSettingsSnapshot,
};

static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);
const V6_SETTINGS: &str = "V2|6|1|2219898347096579939|1700000000000000|fixture|restored|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64";
const V6_FINGERPRINT: u64 = 2_219_898_347_096_579_939;

fn unique_path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "v2-roadmap-5e-{label}-{}-{}",
        std::process::id(),
        NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

fn baseline_state() -> (RuntimeState, PathBuf) {
    let settings_path = unique_path("settings");
    fs::write(&settings_path, V6_SETTINGS).expect("write frozen V6 fixture");
    let repository = FileSettingsRepository::new(settings_path.clone());
    let settings = SettingsPort::new();
    let restored = settings
        .restore(&repository)
        .expect("restore frozen V6 fixture")
        .expect("frozen V6 fixture exists");
    repository
        .save(restored.as_ref())
        .expect("round-trip frozen V6 fixture");
    let staged = restored.candidate().clone();
    (
        RuntimeState {
            runtime: SessionRuntime::new(settings.clone(), 2),
            settings,
            staged,
            repository,
            status: "equivalence fixture".to_owned(),
            market_status: None,
            futures_market_status: None,
            spot_status: None,
            open_interest_status: None,
            market_enabled: false,
        },
        settings_path,
    )
}

fn depth_events() -> [MarketEvent; 2] {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").expect("valid grid");
    let snapshot = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![
            grid.parse_exact_level("100.20", "0.003")
                .expect("valid bid"),
        ],
        asks: vec![
            grid.parse_exact_level("100.30", "0.004")
                .expect("valid ask"),
        ],
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_005,
    };
    let delta = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 99,
        final_update_id: 101,
        previous_final_update_id: Some(97),
        source_generation: 1,
        grid,
        bids: vec![
            grid.parse_exact_level("100.20", "0.005")
                .expect("valid bid update"),
        ],
        asks: vec![],
        exchange_time_us: 2_000_000,
        received_time_us: 2_000_007,
    };
    [
        MarketEvent::DepthSnapshot(snapshot),
        MarketEvent::Depth(delta),
    ]
}

fn apply_depth_event(book: &mut LocalOrderBook, event: &MarketEvent) {
    let outcome = match event {
        MarketEvent::DepthSnapshot(value) => book.apply_snapshot_event(value),
        MarketEvent::Depth(value) => book.apply_delta(value),
        _ => unreachable!("fixture contains only depth events"),
    };
    assert_eq!(outcome, BookApplyOutcome::Applied);
}

fn record_and_flush(recorder: &AsyncDatasetRecorder, record: DatasetRecord, label: &str) {
    recorder.try_record(record);
    for _ in 0..10_000 {
        if recorder.status().queue.depth == 0 {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(
        recorder.status().queue.depth,
        0,
        "base recorder did not drain {label}"
    );
    recorder
        .flush()
        .unwrap_or_else(|error| panic!("flush {label}: {error}"));
}

fn exact_kernel_and_evidence(state: &mut RuntimeState) -> (String, String) {
    let settings = state
        .settings
        .accepted_snapshot()
        .expect("restored settings are accepted");
    let mut evidence = MarketEvidenceStage::from_settings(Some(settings));
    for event in depth_events() {
        assert_eq!(
            state
                .runtime
                .accept_market_input(&event)
                .expect("accept deterministic depth event"),
            MarketApplyOutcome::Accepted
        );
        evidence.apply(
            &event,
            &state.runtime.market_snapshot(),
            &state.runtime.context_snapshot(),
        );
    }
    assert!(state.runtime.sample_context_at(5_000_000));
    state.runtime.supervise_open_positions_at(5_000_100);

    let kernel = format!(
        "market={:?};context={:?};observation={:?};supervision={:?};events={}",
        state.runtime.market_snapshot(),
        state.runtime.context_snapshot(),
        state.runtime.market_observation(),
        state.runtime.supervision(),
        state.runtime.market_events()
    );
    let evidence = format!(
        "snapshot={:?};policy={:?}",
        evidence.snapshot(),
        evidence.replay_policy()
    );
    (kernel, evidence)
}

fn exact_dataset_state(settings: SharedSettingsSnapshot) -> String {
    let root = unique_path("dataset");
    let recorder = AsyncDatasetRecorder::start(Arc::clone(&settings), root.clone())
        .expect("start base recorder fixture");
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    let mut context =
        v2_runtime_core::ContextAggregator::from_settings(Some(Arc::clone(&settings)));
    let cold_context = context.snapshot();
    let mut evidence = MarketEvidenceStage::from_settings(Some(Arc::clone(&settings)));

    for event in depth_events() {
        apply_depth_event(&mut book, &event);
        let market = book.snapshot();
        evidence.apply(&event, &market, &cold_context);
        record_and_flush(
            &recorder,
            DatasetRecord::from_attributed_market_event(&event, &settings),
            "market record",
        );
        record_and_flush(
            &recorder,
            DatasetRecord::from_replayable_evidence(
                evidence.snapshot(),
                evidence.replay_policy(),
                &cold_context,
            ),
            "evidence record",
        );
    }

    let market = book.snapshot();
    let context_snapshot = context.sample_at(5_000_000, &market, None);
    record_and_flush(
        &recorder,
        DatasetRecord::from_context(&MarketObservationSnapshot {
            kind: MarketObservationKind::Cadence,
            observed_at_us: 5_000_000,
            source_timestamp_us: market.last_exchange_time_us,
            market: market.clone(),
            context: context_snapshot,
            last_trade_price: None,
            mark_price: None,
            reference_window_us: settings.operation_profile().policy.fast_window_us,
            visible_depth: market.depth.levels(),
        }),
        "context record",
    );

    let status = recorder.status();
    let run_root = root.join(&status.capture_run_id);
    let recorder_state = format!(
        "queue={}/{}/{}/{}/{};segments={};records={};incomplete={};last_segment_bytes={};source={}/{};active_segment={};manifest_complete={};latency_counts={}/{}/{};error={:?}",
        status.queue.capacity,
        status.queue.depth,
        status.queue.high_water_mark,
        status.queue.drops,
        status.queue.coalesced,
        status.segments,
        status.records,
        status.incomplete_segments,
        status.last_segment_bytes,
        status.source_revision,
        status.source_fingerprint,
        status.active_segment_id,
        status.manifest_complete,
        status.recorder_latency.count,
        status.segment_write_latency.count,
        status.manifest_write_latency.count,
        status.last_error
    );
    drop(recorder);
    let replay = verify_capture_run(&run_root);
    assert!(replay.complete, "{:?}", replay.reason);
    let result = format!("recorder={recorder_state};replay={replay:?}");
    fs::remove_dir_all(root).expect("remove dataset fixture");
    result
}

fn hex(value: &str) -> String {
    value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn extension_off_equivalence_baseline_is_stable() {
    let (mut wire_state, wire_settings_path) = baseline_state();
    wire_state
        .runtime
        .accept_normalized_event(&NormalizedEvent::new(7, 7, 100, 105, "fixture-feed"))
        .expect("frozen canonical fixture");
    wire_state.runtime.supervise_open_positions_at(100);

    let mut snapshot = snapshot(
        &wire_state,
        MarketVisualSnapshot::unavailable(120_000_000),
        0,
    );
    snapshot.supervision_age_us = 0;
    let wire = encode_operator_snapshot(&snapshot);
    let decoded = v2_runtime_core::decode_operator_snapshot(&wire).expect("compatible wire");
    assert_eq!(encode_operator_snapshot(&decoded), wire);
    assert_eq!(wire.split('|').count(), 245);

    let settings_bytes = fs::read_to_string(&wire_settings_path).expect("read V6 round trip");
    assert_eq!(settings_bytes, V6_SETTINGS);
    assert_eq!(snapshot.fingerprint, Some(V6_FINGERPRINT));
    assert_eq!(snapshot.applied_fingerprint, Some(V6_FINGERPRINT));

    assert_eq!(snapshot.canonical_revision, 7);
    assert_eq!(snapshot.canonical_lag_us, 5);
    assert_eq!(snapshot.ticks, 1);
    assert_eq!(snapshot.publication_queue.capacity, 2);
    assert_eq!(snapshot.publication_queue.depth, 1);
    assert_eq!(snapshot.publication_queue.drops, 0);
    assert_eq!(decoded.canonical_revision, snapshot.canonical_revision);
    assert_eq!(decoded.publication_queue, snapshot.publication_queue);
    assert_eq!(decoded.evidence, snapshot.evidence);

    let queues = format!(
        "publication={:?};persistence={:?};diagnostics={:?};evidence={:?};open_interest={:?};recorder={:?};oi_outcomes={}/{}/{};deadline_misses={}",
        snapshot.publication_queue,
        snapshot.persistence_queue,
        snapshot.diagnostics_queue,
        snapshot.evidence_queue,
        snapshot.open_interest_queue,
        snapshot.recorder_queue,
        snapshot.open_interest_drops,
        snapshot.open_interest_rate_limits,
        snapshot.open_interest_backoff_us,
        snapshot.deadline_misses
    );

    let (mut kernel_state, kernel_settings_path) = baseline_state();
    let (kernel, evidence) = exact_kernel_and_evidence(&mut kernel_state);
    let dataset = exact_dataset_state(
        kernel_state
            .settings
            .accepted_snapshot()
            .expect("kernel settings exist"),
    );

    println!("ROADMAP_5E_EQ_SETTINGS={}", hex(&settings_bytes));
    println!("ROADMAP_5E_EQ_KERNEL={}", hex(&kernel));
    println!("ROADMAP_5E_EQ_EVIDENCE={}", hex(&evidence));
    println!("ROADMAP_5E_EQ_QUEUES={}", hex(&queues));
    println!("ROADMAP_5E_EQ_WIRE={}", hex(&wire));
    println!("ROADMAP_5E_EQ_DATASET={}", hex(&dataset));

    fs::remove_file(wire_settings_path).expect("remove wire settings fixture");
    fs::remove_file(kernel_settings_path).expect("remove kernel settings fixture");
}

#[test]
#[ignore = "release-only Roadmap 5E operator publication benchmark"]
fn operator_publication_release_baseline_is_bounded() {
    let (state, settings_path) = baseline_state();
    let snapshot = snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    let iterations = 10_000_u128;

    let started = Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(encode_operator_snapshot(&snapshot));
    }
    let encode_ns = started.elapsed().as_nanos() / iterations;

    let published = RwLock::new(snapshot.clone());
    let started = Instant::now();
    for _ in 0..iterations {
        publish_operator_cache(&published, snapshot.clone());
    }
    let cache_ns = started.elapsed().as_nanos() / iterations;

    assert!(encode_ns < 250_000, "operator encoding exceeded 250 us");
    assert!(
        cache_ns < 50_000,
        "operator cache publication exceeded 50 us"
    );
    println!(
        "ROADMAP_5E_OPERATOR_BASELINE=encode_ns_per_snapshot={encode_ns};cache_ns_per_snapshot={cache_ns}"
    );
    fs::remove_file(settings_path).expect("remove release settings fixture");
}
