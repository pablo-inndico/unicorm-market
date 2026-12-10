//! Tier-0 budget: p95 below 1 ms and zero allocations per evaluation.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use v2_risk_contracts::{PositionSnapshot, ProtectionState, TradeSide, TriggerPriceKind};
use v2_risk_engine::{LiquidationResponse, Tier0Input, Tier0Policy, assess_tier0};
use v2_runtime_core::KillSwitch;

struct Counting;
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
// SAFETY: delegates every call unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static GLOBAL: Counting = Counting;

const EVALUATIONS: usize = 200_000;

#[test]
fn tier0_meets_latency_budget_without_allocating() {
    let policy = Tier0Policy {
        confirmation_deadline_us: 2_000_000,
        liquidation_floor_multiple: 5.0,
        liquidation_response: LiquidationResponse::Exit,
    };
    let base = Tier0Input {
        now_us: 6_000_000,
        kill_switch: KillSwitch::Armed,
        position: PositionSnapshot {
            side: TradeSide::Long,
            quantity: 0.030,
            entry_price: 100_000.0,
            stop_distance_bps: 16.0,
            opened_at_us: 1_000_000,
            quantity_changed_at_us: 1_000_000,
            deadline_at_us: 601_000_000,
        },
        protection: ProtectionState::Confirmed {
            trigger_price: 99_840.0,
            covered_quantity: 0.030,
            trigger_kind: TriggerPriceKind::MarkPrice,
            acknowledged_at_us: 1_000_100,
        },
        venue_connected: true,
        local_observable: true,
        trigger_price: Some(100_010.0),
        liquidation_distance_bps: Some(1_000.0),
    };
    let mut samples_ns = vec![0u64; EVALUATIONS];
    let mut actions = 0u64;
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for (index, sample) in samples_ns.iter_mut().enumerate() {
        // Vary the inputs so every row of the table is exercised.
        let mut input = base;
        input.now_us += index as u64 * 3_000;
        input.local_observable = index % 7 != 0;
        input.venue_connected = index % 11 != 0;
        input.trigger_price = input
            .local_observable
            .then_some(100_010.0 - (index % 400) as f64);
        if index % 13 == 0 {
            input.protection = ProtectionState::Pending {
                requested_at_us: input.now_us - (index as u64 % 5) * 1_000_000,
            };
        }
        let started = Instant::now();
        let decision = assess_tier0(std::hint::black_box(&input), &policy);
        *sample = started.elapsed().as_nanos() as u64;
        actions += u64::from(decision.is_some());
    }
    let allocated = ALLOCATIONS.load(Ordering::Relaxed) - before;
    assert_eq!(allocated, 0, "tier 0 must not allocate");
    samples_ns.sort_unstable();
    let quantile = |q: f64| samples_ns[((EVALUATIONS - 1) as f64 * q) as usize];
    let (p50, p95, p99) = (quantile(0.50), quantile(0.95), quantile(0.99));
    let max = samples_ns[EVALUATIONS - 1];
    println!(
        "tier0 latency ns: p50={p50} p95={p95} p99={p99} max={max} evaluations={EVALUATIONS} actions={actions} allocations={allocated}"
    );
    assert!(actions > 0 && actions < EVALUATIONS as u64);
    assert!(p95 < 1_000_000, "p95 {p95} ns exceeds the 1 ms budget");
}
