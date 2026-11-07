use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, BookApplyOutcome, BookDepth, BookLevel, ContextAggregator,
    Coordinator, CoordinatorConfig, DepthDelta, DepthSnapshot, ExactBookLevel, InstrumentGrid,
    LocalOrderBook, MarketEvent, MarketEvidenceStage, SettingsCandidate, SettingsPort,
    SourceIdentity, SourceVenue,
};

struct CountingAllocator;

static ALLOCATION_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the system allocator receives the original layout unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the pointer and layout came from the system allocator above.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Clone, Copy)]
struct AllocationMark {
    calls: u64,
    bytes: u64,
}

fn allocation_mark() -> AllocationMark {
    AllocationMark {
        calls: ALLOCATION_CALLS.load(Ordering::Relaxed),
        bytes: ALLOCATED_BYTES.load(Ordering::Relaxed),
    }
}

fn allocation_delta(before: AllocationMark) -> AllocationMark {
    let after = allocation_mark();
    AllocationMark {
        calls: after.calls.saturating_sub(before.calls),
        bytes: after.bytes.saturating_sub(before.bytes),
    }
}

fn level(grid: InstrumentGrid, price: u64, quantity: u64) -> ExactBookLevel {
    grid.parse_exact_level(&price.to_string(), &quantity.to_string())
        .expect("benchmark level is on grid")
}

fn l1000_snapshot(generation: u64, sequence: u64) -> DepthSnapshot {
    let grid = InstrumentGrid::decimal_atoms();
    DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: sequence,
        source_generation: generation,
        grid,
        bids: (0..1_000)
            .map(|offset| level(grid, 10_000 - offset, 1))
            .collect(),
        asks: (0..1_000)
            .map(|offset| level(grid, 10_001 + offset, 1))
            .collect(),
        exchange_time_us: sequence,
        received_time_us: sequence,
    }
}

fn main() {
    let snapshot_iterations = 100_u128;
    let mut snapshot_ns = 0_u128;
    let mut snapshot_allocations = 0_u64;
    let mut snapshot_allocated_bytes = 0_u64;
    for generation in 1..=snapshot_iterations as u64 {
        let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
        let snapshot = l1000_snapshot(generation, generation);
        let allocations = allocation_mark();
        let started = Instant::now();
        assert_eq!(
            book.apply_snapshot_event(&snapshot),
            BookApplyOutcome::Applied
        );
        snapshot_ns += started.elapsed().as_nanos();
        let delta = allocation_delta(allocations);
        snapshot_allocations += delta.calls;
        snapshot_allocated_bytes += delta.bytes;
        black_box(book.snapshot());
    }

    let grid = InstrumentGrid::decimal_atoms();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    assert_eq!(
        book.apply_snapshot_event(&l1000_snapshot(1, 100)),
        BookApplyOutcome::Applied
    );
    let update_iterations = 10_000_u64;
    let allocations = allocation_mark();
    let started = Instant::now();
    for index in 0..update_iterations {
        let final_update_id = 101 + index;
        assert_eq!(
            book.apply_delta(&DepthDelta {
                symbol: "BTCUSDT".to_owned(),
                first_update_id: if index == 0 { 100 } else { final_update_id },
                final_update_id,
                previous_final_update_id: Some(final_update_id - 1),
                source_generation: 1,
                grid,
                bids: vec![level(grid, 10_000, 1 + index % 10)],
                asks: vec![],
                exchange_time_us: final_update_id,
                received_time_us: final_update_id,
            }),
            BookApplyOutcome::Applied
        );
    }
    let update_elapsed = started.elapsed();
    let update_allocations = allocation_delta(allocations);

    let market = book.snapshot();
    let depths = [
        BookDepth::L1,
        BookDepth::L5,
        BookDepth::L10,
        BookDepth::L20,
        BookDepth::L50,
        BookDepth::L100,
        BookDepth::L500,
        BookDepth::L1000,
    ];
    let view_iterations = 10_000_u128;
    let allocations = allocation_mark();
    let started = Instant::now();
    for _ in 0..view_iterations {
        for depth in depths {
            black_box(market.rank_view(depth));
        }
        black_box(market.distance_view(25));
    }
    let view_elapsed = started.elapsed();
    let view_allocations = allocation_delta(allocations);

    let queue_iterations = 10_000_u64;
    let mut coordinator = Coordinator::new(CoordinatorConfig {
        publication_capacity: 1,
    });
    let started = Instant::now();
    for revision in 1..=queue_iterations {
        coordinator
            .accept(revision, revision, revision + 1)
            .expect("canonical queue benchmark input");
    }
    let queue_elapsed = started.elapsed();
    let coordinator = coordinator.snapshot();
    let queue = coordinator.publication_queue;

    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("benchmark settings");
    let context = ContextAggregator::from_settings(Some(Arc::clone(&shared))).snapshot();
    let mut evidence = MarketEvidenceStage::from_settings(Some(shared));
    let evidence_iterations = 10_000_u64;
    let allocations = allocation_mark();
    let started = Instant::now();
    for sequence in 1..=evidence_iterations {
        let event_time_us = sequence * 1_000;
        evidence.apply(
            &MarketEvent::AggressorTrade(AggressorTradeEvent {
                source: SourceIdentity {
                    venue: SourceVenue::FuturesPerpetual,
                    instrument: "BTCUSDT".to_owned(),
                    sequence,
                    event_time_us,
                    receive_time_us: event_time_us,
                    source_revision: 1,
                    source_fingerprint: 1,
                },
                side: if sequence % 2 == 0 {
                    AggressorSide::Buy
                } else {
                    AggressorSide::Sell
                },
                price: 10_000.0,
                quantity: 1.0,
            }),
            &market,
            &context,
        );
    }
    let evidence_elapsed = started.elapsed();
    let evidence_allocations = allocation_delta(allocations);
    let retained_payload_bytes = (market.retained_bid_levels + market.retained_ask_levels)
        * (std::mem::size_of::<ExactBookLevel>() + std::mem::size_of::<BookLevel>());

    assert!(snapshot_allocations / snapshot_iterations as u64 <= 500);
    assert!(snapshot_allocated_bytes / snapshot_iterations as u64 <= 256 * 1_024);
    assert!(update_allocations.calls / update_iterations <= 20);
    assert!(update_allocations.bytes / update_iterations <= 160 * 1_024);
    assert_eq!(view_allocations.calls, 0);
    assert_eq!(market.retained_bid_levels, 1_000);
    assert_eq!(market.retained_ask_levels, 1_000);
    assert_eq!(queue.depth, 1);
    assert_eq!(queue.high_water_mark, 1);
    assert_eq!(queue.drops, 0);
    assert!(evidence_allocations.calls / evidence_iterations <= 40);
    assert!(evidence_allocations.bytes / evidence_iterations <= 32 * 1_024);

    println!(
        "snapshot_ns_per_apply={} snapshot_allocs_per_apply={} snapshot_bytes_per_apply={}",
        snapshot_ns / snapshot_iterations,
        u128::from(snapshot_allocations) / snapshot_iterations,
        u128::from(snapshot_allocated_bytes) / snapshot_iterations,
    );
    println!(
        "update_ns_per_event={} update_allocs_per_event={} update_bytes_per_event={}",
        update_elapsed.as_nanos() / u128::from(update_iterations),
        u128::from(update_allocations.calls) / u128::from(update_iterations),
        u128::from(update_allocations.bytes) / u128::from(update_iterations),
    );
    println!(
        "views_ns_per_set={} view_allocations={} retained_payload_bytes={}",
        view_elapsed.as_nanos() / view_iterations,
        view_allocations.calls,
        retained_payload_bytes,
    );
    println!(
        "queue_ns_per_event={} queue_depth={} queue_high_water={} queue_coalesced={} queue_drops={}",
        queue_elapsed.as_nanos() / u128::from(queue_iterations),
        queue.depth,
        queue.high_water_mark,
        queue.coalesced,
        queue.drops,
    );
    println!(
        "source_receive_p95_us={} canonical_processing_p95_us={} end_to_end_p95_us={} deadline_misses={}",
        coordinator.source_receive_latency.p95_us.unwrap_or(0),
        coordinator.canonical_processing_latency.p95_us.unwrap_or(0),
        coordinator.end_to_end_latency.p95_us.unwrap_or(0),
        coordinator.deadline_misses,
    );
    println!(
        "evidence_ns_per_event={} evidence_allocs_per_event={} evidence_bytes_per_event={}",
        evidence_elapsed.as_nanos() / u128::from(evidence_iterations),
        evidence_allocations.calls / evidence_iterations,
        evidence_allocations.bytes / evidence_iterations,
    );
}
