use std::{
    fs,
    io::Read,
    os::unix::ffi::OsStrExt,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_dataset::{
    BaseCaptureRunId, RpiDepthGenerationMetadata, RpiDepthGenerationReason,
    RpiDepthGenerationRecord, RpiDepthRecord, RpiDepthRecorder, RpiDepthRecorderAdmission,
    RpiDepthRecorderConfig, read_rpi_depth_capture,
};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthApplyOutcome, RpiDepthBook,
    RpiDepthGridEndpoint, RpiDepthGridFilter, RpiDepthGridProvenance, RpiDepthLossCause,
    RpiDepthObservation, RpiDepthSnapshot, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{
    BookDepth, BookValidity, DepthDelta, DepthSnapshot, ExactBookLevel, InstrumentGrid,
    MarketApplyOutcome, MarketEvent, PriceTicks, QuantityLots, SessionRuntime, SettingsCandidate,
    SettingsPort,
};

use crate::observation_pipeline::{
    rpi_depth_ingress::{RpiDepthIngress, RpiDepthIngressOutcome},
    rpi_depth_mapper::RpiDepthWorkItem,
};

use super::*;

const ITEM_CAPACITY: usize = 512;
const BYTE_CAPACITY: usize = 8 * 1024 * 1024;
const SEGMENT_BYTES: usize = 1024 * 1024;
const VIRTUAL_MILLISECONDS: u64 = 60_000;
const BURST_START_MS: u64 = 30_000;
const BURST_END_MS: u64 = 35_000;
const REAL_MICROS_PER_VIRTUAL_MILLISECOND: u64 = 100;
const EXPECTED_ATTEMPTS: u64 = 65_000;

#[derive(Default)]
struct RpiLoadSummary {
    attempted: u64,
    accepted: u64,
    full: u64,
    applied: u64,
    recorder_rejections: u64,
    elapsed: Duration,
}

#[test]
#[ignore = "release-only Slice-B maximum-payload saturation gate"]
fn rpi_maximum_payload_saturation_is_bounded_and_normal_book_recovers() {
    let settings = load_settings();
    let levels = max_levels();
    let incremental = prove_incremental_flush(&settings, &levels);

    let root = unique_root("rpi-max-load");
    let base = BaseCaptureRunId::new("base-rpi-max-load").unwrap();
    let recorder = RpiDepthRecorder::start(
        root.clone(),
        settings.clone(),
        base.clone(),
        recorder_config(SEGMENT_BYTES),
    )
    .unwrap();
    let blocked = block_first_rpi_segment(&root, &settings, &base);
    let (ingress, mut receiver) = RpiDepthIngress::with_limits(ITEM_CAPACITY, BYTE_CAPACITY);
    let done = Arc::new(AtomicBool::new(false));
    let start = Arc::new(Barrier::new(2));
    let consumer_done = Arc::clone(&done);
    let consumer = thread::spawn(move || {
        let recorder = recorder;
        let mut book = RpiDepthBook::new(1_000).unwrap();
        let mut result = RpiLoadSummary::default();
        loop {
            if let Some(item) = receiver.try_next() {
                match book.apply_ref(&item.observation) {
                    RpiDepthApplyOutcome::AppliedSnapshot => {
                        result.applied += 1;
                        let identity = item.observation.identity();
                        let (grid, provenance) = item
                            .observation
                            .grid_metadata()
                            .expect("load observations retain exact grid provenance");
                        let generation = RpiDepthRecord::Generation(RpiDepthGenerationRecord {
                            identity,
                            previous_generation: identity
                                .source_generation
                                .checked_sub(1)
                                .filter(|value| *value > 0),
                            transition_time_us: identity.source_generation * 1_000,
                            reason: RpiDepthGenerationReason::Recovery,
                            metadata: RpiDepthGenerationMetadata::Exact { grid, provenance },
                        });
                        if recorder.try_record(generation, item.settings.clone())
                            != RpiDepthRecorderAdmission::Accepted
                            || recorder.try_record(
                                RpiDepthRecord::Observation(item.observation),
                                item.settings,
                            ) != RpiDepthRecorderAdmission::Accepted
                        {
                            result.recorder_rejections += 1;
                        }
                    }
                    RpiDepthApplyOutcome::Rejected(loss) => {
                        let _ = recorder.try_record(RpiDepthRecord::Loss(loss), item.settings);
                    }
                    RpiDepthApplyOutcome::AppliedDelta | RpiDepthApplyOutcome::StaleGeneration => {}
                }
            } else if consumer_done.load(Ordering::Acquire) {
                break;
            } else {
                std::hint::spin_loop();
            }
        }
        (recorder, book.snapshot(), result)
    });

    let producer_ingress = ingress.clone();
    let producer_settings = settings.clone();
    let producer_levels = Arc::clone(&levels);
    let producer_done = Arc::clone(&done);
    let producer_start = Arc::clone(&start);
    let producer = thread::spawn(move || {
        producer_start.wait();
        let started = Instant::now();
        let mut result = RpiLoadSummary::default();
        for millisecond in 0..VIRTUAL_MILLISECONDS {
            let count = 1 + usize::from((BURST_START_MS..BURST_END_MS).contains(&millisecond));
            for _ in 0..count {
                result.attempted += 1;
                let observation =
                    max_snapshot(&producer_settings, result.attempted, &producer_levels);
                let charged_bytes = observation.charged_bytes();
                match producer_ingress.try_publish(RpiDepthWorkItem {
                    observation,
                    settings: producer_settings.clone(),
                    charged_bytes,
                    admitted_at: Instant::now(),
                }) {
                    RpiDepthIngressOutcome::Accepted => result.accepted += 1,
                    RpiDepthIngressOutcome::Full => result.full += 1,
                    RpiDepthIngressOutcome::Disconnected => panic!("RPI ingress disconnected"),
                }
            }
            let scheduled = started
                + Duration::from_micros((millisecond + 1) * REAL_MICROS_PER_VIRTUAL_MILLISECOND);
            while Instant::now() < scheduled {
                std::hint::spin_loop();
            }
        }
        result.elapsed = started.elapsed();
        producer_done.store(true, Ordering::Release);
        result
    });

    let mut runtime = normal_runtime();
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(normal_snapshot(
                1, 100, 1_000_000,
            )))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    let initial_checksum = runtime.market_snapshot().checksum;
    let mut normal_cpu_us = Vec::with_capacity(6_002);
    let mut normal_wall_us = Vec::with_capacity(6_002);
    LOAD_ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    LOAD_ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    let allocator_baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Relaxed);
    LOAD_HIGH_WATER_BYTES.store(allocator_baseline, Ordering::Relaxed);
    MEASURE_LOAD_ALLOCATIONS.store(true, Ordering::Release);
    start.wait();
    let normal_started = Instant::now();
    for index in 0..6_000_u64 {
        let sequence = 101 + index;
        let event = normal_delta(sequence, 1_000_001 + index);
        let wall = Instant::now();
        let cpu = handoff_cpu_started();
        assert_eq!(
            runtime
                .accept_market_input(&MarketEvent::Depth(event))
                .unwrap(),
            MarketApplyOutcome::Accepted
        );
        normal_cpu_us.push(narrow_latency(u128::from(handoff_cpu_elapsed_us(cpu))));
        normal_wall_us.push(narrow_latency(wall.elapsed().as_micros()));
        runtime.supervise_open_positions_at(1_000_001 + index);
        let scheduled = normal_started + Duration::from_millis(index + 1);
        while Instant::now() < scheduled {
            std::hint::spin_loop();
        }
    }
    assert!(runtime.invalidate_depth_source("RPI-isolation recovery proof"));
    assert_eq!(
        runtime.market_snapshot().validity,
        BookValidity::GapDetected
    );
    assert_ne!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(normal_snapshot(
                1, 7_000, 7_000_001,
            )))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(normal_snapshot(
                2, 7_001, 7_000_002,
            )))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    let recovered = runtime.market_snapshot();
    assert_eq!(recovered.validity, BookValidity::Valid);
    assert_eq!(recovered.source_generation, 2);
    assert_eq!(recovered.checksum, initial_checksum);
    assert_eq!(runtime.supervision().ticks, 6_000);

    let produced = producer.join().unwrap();
    let (recorder, rpi_book, consumed) = consumer.join().unwrap();
    let ingress_status = ingress.snapshot();
    let ingress_losses = ingress.take_losses();
    let recorder_status = recorder.status();
    release_blocked_rpi_segment(blocked);
    recorder.close().unwrap();

    normal_cpu_us.sort_unstable();
    normal_wall_us.sort_unstable();
    let normal_cpu_p99 = percentile(&normal_cpu_us, 99);
    let normal_cpu_max = *normal_cpu_us.last().unwrap();
    let normal_wall_p99 = percentile(&normal_wall_us, 99);
    let normal_wall_max = *normal_wall_us.last().unwrap();
    assert_eq!(produced.attempted, EXPECTED_ATTEMPTS);
    assert_eq!(produced.accepted + produced.full, EXPECTED_ATTEMPTS);
    assert!(produced.full > 0, "saturation must be attributed");
    assert!(produced.attempted as f64 / produced.elapsed.as_secs_f64() >= 1_250.0);
    assert_eq!(ingress_status.depth, 0);
    assert!(ingress_status.item_high_water <= ITEM_CAPACITY);
    assert!(ingress_status.byte_high_water <= BYTE_CAPACITY);
    assert_eq!(ingress_status.drops, produced.full);
    assert_eq!(
        ingress_status.loss_boundaries as u64 + ingress_status.lineage_overflow,
        ingress_status.drops,
        "every ingress degradation must remain exactly attributed"
    );
    assert!(ingress_losses.iter().all(|loss| matches!(
        loss.lineage.cause,
        RpiDepthLossCause::AdmissionItemLimit | RpiDepthLossCause::AdmissionByteLimit
    )));
    assert!(consumed.applied > 0);
    let rpi_book = rpi_book.expect("at least one maximum RPI snapshot must apply");
    assert_eq!(
        (rpi_book.retained_bid_levels, rpi_book.retained_ask_levels),
        (1_000, 1_000)
    );
    assert!(recorder_status.retained_bytes <= BYTE_CAPACITY);
    assert!(recorder_status.byte_high_water <= BYTE_CAPACITY);
    assert!(recorder_status.high_water <= ITEM_CAPACITY);
    assert!(recorder_status.drops > 0);
    assert_eq!(
        recorder_status.drops, consumed.recorder_rejections,
        "every recorder rejection must remain RPI-local and counted"
    );
    assert!(normal_cpu_p99 < 2_000, "normal CPU p99 {normal_cpu_p99} us");
    assert!(normal_cpu_max < 5_000, "normal CPU max {normal_cpu_max} us");
    assert!(
        normal_wall_p99 < 50_000,
        "normal wall p99 {normal_wall_p99} us"
    );
    assert!(
        normal_wall_max < 1_000_000,
        "normal wall max {normal_wall_max} us"
    );

    drop(runtime);
    drop(rpi_book);
    drop(ingress);
    drop(levels);
    drop(settings);
    fs::remove_dir_all(root).unwrap();
    let allocator_live = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(allocator_baseline);
    let allocator_high_water = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(allocator_baseline);
    let allocation_calls = LOAD_ALLOCATION_CALLS.load(Ordering::Relaxed);
    let allocated_bytes = LOAD_ALLOCATED_BYTES.load(Ordering::Relaxed);
    MEASURE_LOAD_ALLOCATIONS.store(false, Ordering::Release);
    assert!(
        allocator_live < 64 * 1024 * 1024,
        "RPI live bytes {allocator_live}"
    );
    assert!(
        allocator_high_water < 96 * 1024 * 1024,
        "RPI high-water {allocator_high_water}"
    );
    println!(
        "ROADMAP_5E_RPI_LOAD=attempts={};accepted={};ingress_drops={};applied={};recorder_drops={};virtual_s=60;burst_s=5;wall_ms={};normal_cpu_p99_us={normal_cpu_p99};normal_cpu_max_us={normal_cpu_max};normal_wall_p99_us={normal_wall_p99};normal_wall_max_us={normal_wall_max};allocator_calls={allocation_calls};allocator_allocated_bytes={allocated_bytes};allocator_live_delta_bytes={allocator_live};allocator_high_water_delta_bytes={allocator_high_water};ingress_item_high_water={};ingress_byte_high_water={};recorder_item_high_water={};recorder_byte_high_water={};incremental_segments={};incremental_item_high_water={};incremental_byte_high_water={}",
        produced.attempted,
        produced.accepted,
        produced.full,
        consumed.applied,
        recorder_status.drops,
        produced.elapsed.as_millis(),
        ingress_status.item_high_water,
        ingress_status.byte_high_water,
        recorder_status.high_water,
        recorder_status.byte_high_water,
        incremental.segment_count,
        incremental.item_high_water,
        incremental.byte_high_water,
    );
}

struct IncrementalFlushProof {
    segment_count: u64,
    item_high_water: usize,
    byte_high_water: usize,
}

fn load_settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.depth_queue_capacity = ITEM_CAPACITY;
    candidate.dataset_policy.retention_segments = 128;
    port.apply(candidate).unwrap()
}

fn normal_runtime() -> SessionRuntime {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.book_depth = BookDepth::L20;
    port.apply(candidate).unwrap();
    SessionRuntime::new(port, 1)
}

fn recorder_config(segment_max_bytes: usize) -> RpiDepthRecorderConfig {
    RpiDepthRecorderConfig {
        item_capacity: ITEM_CAPACITY,
        byte_capacity: BYTE_CAPACITY,
        segment_max_bytes,
        retention_segments: 128,
        loss_lineage_capacity: ITEM_CAPACITY,
    }
}

fn max_levels() -> Arc<(Vec<ExactBookLevel>, Vec<ExactBookLevel>)> {
    Arc::new((
        (0..1_000)
            .map(|index| ExactBookLevel {
                price: PriceTicks(2_000_000 - index),
                quantity: QuantityLots(index + 1),
            })
            .collect(),
        (0..1_000)
            .map(|index| ExactBookLevel {
                price: PriceTicks(2_000_001 + index),
                quantity: QuantityLots(index + 1),
            })
            .collect(),
    ))
}

fn max_snapshot(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
    levels: &(Vec<ExactBookLevel>, Vec<ExactBookLevel>),
) -> RpiDepthObservation {
    let provenance = RpiDepthGridProvenance {
        endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
        market_family: MarketFamily::UsdM,
        symbol: PairIdentity::new("BTCUSDT").unwrap(),
        price_filter: RpiDepthGridFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
        metadata_fetch_time_us: generation * 1_000,
        source_generation: generation,
    };
    RpiDepthObservation::Snapshot(RpiDepthSnapshot {
        identity: SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::RpiDepth,
            IdentityProvenance::PayloadVerified,
            generation,
            settings.revision(),
            settings.fingerprint(),
        ),
        last_update_id: generation,
        event_time_us: generation * 1_000,
        transaction_time_us: generation * 1_000,
        transport_receive_time_us: generation * 1_000 + 5,
        admission_time_us: generation * 1_000 + 10,
        apply_ordinal: 0,
        grid: InstrumentGrid::decimal_atoms(),
        grid_provenance: Some(provenance),
        bids: levels.0.clone(),
        asks: levels.1.clone(),
        provider_hides_crossed_levels: true,
    })
}

fn normal_snapshot(generation: u64, sequence: u64, time_us: u64) -> DepthSnapshot {
    let levels = max_levels();
    DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: sequence,
        source_generation: generation,
        grid: InstrumentGrid::decimal_atoms(),
        bids: levels.0.clone(),
        asks: levels.1.clone(),
        exchange_time_us: time_us,
        received_time_us: time_us,
    }
}

fn normal_delta(sequence: u64, time_us: u64) -> DepthDelta {
    DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: if sequence == 101 { 100 } else { sequence },
        final_update_id: sequence,
        previous_final_update_id: Some(sequence - 1),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![ExactBookLevel {
            price: PriceTicks(2_000_000),
            quantity: QuantityLots((sequence % 100) as i64 + 1),
        }],
        asks: Vec::new(),
        exchange_time_us: time_us,
        received_time_us: time_us,
    }
}

fn prove_incremental_flush(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    levels: &(Vec<ExactBookLevel>, Vec<ExactBookLevel>),
) -> IncrementalFlushProof {
    let root = unique_root("rpi-incremental-flush");
    let base = BaseCaptureRunId::new("base-rpi-incremental-flush").unwrap();
    let recorder = RpiDepthRecorder::start(
        root.clone(),
        settings.clone(),
        base.clone(),
        recorder_config(256 * 1024),
    )
    .unwrap();
    for generation in 1..=40 {
        assert_eq!(
            recorder.try_record(
                RpiDepthRecord::Observation(max_snapshot(settings, generation, levels)),
                settings.clone(),
            ),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let pressure = loop {
        let status = recorder.status();
        if status.segments >= 2 {
            assert!(status.records < ITEM_CAPACITY as u64);
            assert!(status.retained_bytes <= BYTE_CAPACITY);
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "RPI recorder did not flush by bytes"
        );
        thread::yield_now();
    };
    recorder.close().unwrap();
    let capture =
        read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint()).unwrap();
    assert_eq!(capture.records.len(), 40);
    assert!(capture.segment_count >= 3);
    let proof = IncrementalFlushProof {
        segment_count: capture.segment_count,
        item_high_water: pressure.high_water,
        byte_high_water: pressure.byte_high_water,
    };
    fs::remove_dir_all(root).unwrap();
    proof
}

struct BlockedRpiSegment {
    path: PathBuf,
}

fn block_first_rpi_segment(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    base: &BaseCaptureRunId,
) -> BlockedRpiSegment {
    let family =
        RpiDepthRecorder::family_root(root, settings.revision(), settings.fingerprint(), base);
    let deadline = Instant::now() + Duration::from_secs(5);
    let run = loop {
        if let Some(path) = fs::read_dir(&family).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| path.is_dir())
        }) {
            break path;
        }
        assert!(Instant::now() < deadline, "RPI recorder run root missing");
        thread::yield_now();
    };
    let path = run.join("segment-00000000000000000001.partial");
    let path_bytes = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: the NUL-terminated path is valid for this call and belongs to a
    // unique test root. The matching reader below always releases the writer.
    assert_eq!(unsafe { libc::mkfifo(path_bytes.as_ptr(), 0o600) }, 0);
    BlockedRpiSegment { path }
}

fn release_blocked_rpi_segment(blocked: BlockedRpiSegment) {
    let mut reader = fs::File::open(&blocked.path).unwrap();
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).unwrap();
}
