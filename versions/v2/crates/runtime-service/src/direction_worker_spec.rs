//! The direction owner at the post-accept seam: additive, and absent from
//! every existing output of the evidence worker.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use v2_runtime_core::{
    ContextAggregator, DepthDelta, EvidenceSnapshot, InstrumentGrid, LatencyWindow, MarketEvent,
    SettingsCandidate, SettingsPort,
};

use super::spec::{T0, market, operation};
use super::{DirectionOwner, DirectionReader, Measure, RollingState, measure_snapshots};
use crate::evidence_pipeline::{EvidencePipelineCommand, EvidenceWorkItem, QueuedEvidenceWorkItem};
use crate::evidence_pipeline_worker::{EvidenceWorkerContext, new_publication, run as run_worker};

/// Exchange times, after `T0`, of the accepted depth events of a run.
const EVENTS_US: [u64; 4] = [0, 400_000, 1_000_000, 2_500_000];

/// Runs one evidence worker over `EVENTS_US` and returns what it published:
/// the evidence snapshot and the number of commands it timed.
fn run(direction: Option<DirectionOwner>) -> (EvidenceSnapshot, u64) {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let latest = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
    let processing = Arc::new(Mutex::new(LatencyWindow::new(16)));
    let status = Arc::new(RwLock::new(
        crate::evidence_recorder::empty_recorder_status(),
    ));
    let (command, receiver) = mpsc::sync_channel(8);
    let (loss, loss_receiver) = crate::evidence_loss::loss_channel(8);
    let context = EvidenceWorkerContext {
        receiver,
        loss_receiver,
        latest: latest.clone(),
        depth: Arc::new(AtomicU64::new(EVENTS_US.len() as u64)),
        processing: processing.clone(),
        loss_overflows: Arc::new(AtomicU64::new(0)),
        recorder_status: new_publication(status),
        dataset_root: std::env::temp_dir().join("v2-direction-worker-spec-unused"),
    };
    let worker = thread::spawn(move || {
        run_worker(
            context,
            #[cfg(feature = "roadmap-6-analysis")]
            None,
            direction,
        );
    });
    for (index, after_us) in EVENTS_US.into_iter().enumerate() {
        let update = index as u64 + 1;
        let event = MarketEvent::Depth(DepthDelta {
            symbol: "BTCUSDT".into(),
            first_update_id: update,
            final_update_id: update,
            previous_final_update_id: Some(update - 1),
            source_generation: 1,
            grid: InstrumentGrid::decimal_atoms(),
            bids: Vec::new(),
            asks: Vec::new(),
            exchange_time_us: T0 + after_us,
            received_time_us: T0 + after_us + 40_000,
        });
        let item = EvidenceWorkItem {
            event,
            market: market(after_us),
            context: ContextAggregator::from_settings(Some(settings.clone())).snapshot(),
            settings: settings.clone(),
        };
        let queued = QueuedEvidenceWorkItem {
            direction_eligible: true,
            item,
            handed_off_at: Instant::now(),
        };
        command
            .send(EvidencePipelineCommand::Market(queued))
            .unwrap();
    }
    let timed = || processing.lock().unwrap().summary().count as u64;
    let deadline = Instant::now() + Duration::from_secs(5);
    while timed() < EVENTS_US.len() as u64 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    drop((command, loss));
    worker.join().expect("the evidence worker never panics");
    let published = latest.read().unwrap().clone();
    (published, timed())
}

fn measuring(measure: Measure) -> (DirectionOwner, DirectionReader) {
    DirectionOwner::with_measure(operation("direction.mode = measure"), measure).unwrap()
}

#[test]
fn the_worker_publishes_one_record_per_decision_instant_in_measure_mode() {
    let (owner, reader) = measuring(measure_snapshots);
    let (_, timed) = run(Some(owner));
    assert_eq!(timed, EVENTS_US.len() as u64);
    let instants: Vec<u64> = reader
        .records
        .try_iter()
        .map(|record| record.instant_us())
        .collect();
    assert_eq!(instants, [T0, T0 + 1_000_000, T0 + 2_500_000]);
    assert_eq!(reader.counters.failures.load(Ordering::Acquire), 0);
}

fn failing(
    _: &v2_runtime_core::MarketStateSnapshot,
    _: &EvidenceSnapshot,
    _: &RollingState,
    _: &v2_operation_settings::OperationSnapshot,
    _: u64,
    _: u64,
) -> Option<v2_direction_host::Measurement> {
    panic!("a measurement that fails")
}

#[test]
fn every_existing_output_is_the_same_without_an_owner_with_one_and_with_a_failing_one() {
    let (baseline, baseline_timed) = run(None);
    assert!(
        baseline.revision > 0,
        "the worker published nothing to compare"
    );

    let (owner, reader) = measuring(measure_snapshots);
    assert_eq!(run(Some(owner)), (baseline.clone(), baseline_timed));
    assert_eq!(reader.counters.published.load(Ordering::Acquire), 3);

    let (owner, reader) = measuring(failing);
    assert_eq!(run(Some(owner)), (baseline, baseline_timed));
    assert_eq!(reader.counters.failures.load(Ordering::Acquire), 1);
    assert_eq!(reader.records.try_iter().count(), 0);
}

fn slow(
    market: &v2_runtime_core::MarketStateSnapshot,
    evidence: &EvidenceSnapshot,
    state: &RollingState,
    settings: &v2_operation_settings::OperationSnapshot,
    exchange: u64,
    received: u64,
) -> Option<v2_direction_host::Measurement> {
    thread::sleep(Duration::from_millis(200));
    measure_snapshots(market, evidence, state, settings, exchange, received)
}

#[test]
fn a_slow_owner_never_delays_the_handoff_that_follows_acceptance() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (owner, reader) = measuring(slow);
    let pipeline = crate::evidence_pipeline::EvidencePipeline::start_measuring(2, Some(owner));
    let started = Instant::now();
    for second in 0..40_u64 {
        let after_us = second * 1_000_000;
        pipeline.try_publish(EvidenceWorkItem {
            event: MarketEvent::Depth(DepthDelta {
                symbol: "BTCUSDT".into(),
                first_update_id: second + 1,
                final_update_id: second + 1,
                previous_final_update_id: Some(second),
                source_generation: 1,
                grid: InstrumentGrid::decimal_atoms(),
                bids: Vec::new(),
                asks: Vec::new(),
                exchange_time_us: T0 + after_us,
                received_time_us: T0 + after_us + 40_000,
            }),
            market: market(after_us),
            context: ContextAggregator::from_settings(Some(settings.clone())).snapshot(),
            settings: settings.clone(),
        });
    }
    // Forty handoffs against an owner that takes 200 ms each: the producer
    // side never waits, it sheds load into the bounded queue's drop count.
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "{:?}",
        started.elapsed()
    );
    let first = reader.records.recv_timeout(Duration::from_secs(5));
    assert_eq!(first.map(|record| record.instant_us()), Ok(T0));
}
