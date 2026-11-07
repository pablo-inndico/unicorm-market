use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord, verify_capture_run};
use v2_runtime_core::{EvidenceSnapshot, SettingsCandidate, SettingsPort};

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static PEAK_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        let live =
            LIVE_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed) + layout.size() as u64;
        PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
        // SAFETY: forwarding the unchanged layout to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: forwarding the original pointer and layout to the system allocator.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn main() {
    const EVENTS: u64 = 20_000;
    let settings_port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.queue_capacity = 1;
    candidate.dataset_policy.segment_rows = 1;
    candidate.dataset_policy.retention_segments = 4;
    let settings = settings_port.apply(candidate).expect("valid settings");
    let root = std::env::temp_dir().join(format!("v2-dataset-benchmark-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let recorder = AsyncDatasetRecorder::start(settings, root.clone()).expect("recorder start");
    let row = DatasetRecord::from_evidence(&EvidenceSnapshot::unavailable());

    ALLOCATIONS.store(0, Ordering::Relaxed);
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    let handoff_started = Instant::now();
    for _ in 0..EVENTS {
        recorder.try_record(row.clone());
    }
    let handoff_ns = handoff_started.elapsed().as_nanos() as u64;
    recorder.flush().expect("flush");
    let status = recorder.status();
    let run_root = root.join(&status.capture_run_id);
    let replay_started = Instant::now();
    let integrity = verify_capture_run(&run_root);
    let replay_us = replay_started.elapsed().as_micros() as u64;

    println!("events={EVENTS}");
    println!("handoff_ns_per_event={}", handoff_ns / EVENTS);
    println!(
        "handoff_allocations={}",
        ALLOCATIONS.load(Ordering::Relaxed)
    );
    println!(
        "handoff_allocated_bytes={}",
        ALLOCATED_BYTES.load(Ordering::Relaxed)
    );
    println!("live_bytes={}", LIVE_BYTES.load(Ordering::Relaxed));
    println!("peak_bytes={}", PEAK_BYTES.load(Ordering::Relaxed));
    println!("queue_capacity={}", status.queue.capacity);
    println!("queue_high_water={}", status.queue.high_water_mark);
    println!("queue_drops={}", status.queue.drops);
    println!("persisted_rows={}", status.records);
    println!("last_segment_bytes={}", status.last_segment_bytes);
    println!(
        "segment_write_p95_us={}",
        status.segment_write_latency.p95_us.unwrap_or(0)
    );
    println!(
        "manifest_write_p95_us={}",
        status.manifest_write_latency.p95_us.unwrap_or(0)
    );
    println!("replay_us={replay_us}");
    println!("replay_complete={}", integrity.complete);

    assert!(handoff_ns / EVENTS < 250_000);
    assert!(status.queue.high_water_mark <= status.queue.capacity);
    assert!(status.queue.drops > 0);
    assert!(status.segment_write_latency.count > 0);
    assert!(status.manifest_write_latency.count > 0);
    let _ = fs::remove_dir_all(root);
}
