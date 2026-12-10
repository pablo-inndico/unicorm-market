#![cfg(test)]
//! Latency and allocation budget of the exit lab's hot path. Run with
//! `cargo test --release -p v2-signal-shadow latency -- --nocapture` to
//! read the measured figures; the assertions are loose enough for a debug
//! build on a busy machine.
use crate::{Algorithm, ExitLab, LabEntry, LabFees};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use v2_entry_signals::{PathOutcome, driftless_passage};
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::TradeSide;

/// Counts the allocations of the thread that asked for the count.
struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
thread_local! {
    static COUNTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTED.try_with(std::cell::Cell::get).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const SECOND: u64 = 1_000_000;
const START: u64 = 1_000_000 * SECOND;
const MID: f64 = 50_000.0;
const PATHS: i64 = 100;

fn entry(candidate_id: i64) -> LabEntry {
    LabEntry {
        candidate_id,
        algorithm: Algorithm::ALL[candidate_id as usize % 4],
        side: if candidate_id % 2 == 0 {
            TradeSide::Long
        } else {
            TradeSide::Short
        },
        at_us: START,
        mid: MID,
        spread_bps: 0.02,
        target_bps: 60.0,
        stop_bps: 40.0,
        sigma_bps: 40.0,
    }
}

/// A lab whose grids are already admitted, so the economic rows run.
fn taught_lab() -> ExitLab {
    let settings = OperationCandidate::default().accept(1).unwrap();
    let fees = LabFees {
        maker_bps: 2.0,
        taker_bps: 5.0,
    };
    let mut lab = ExitLab::new(settings, fees);
    for round in 0..6u64 {
        let base = START - (round + 1) * 700 * SECOND;
        for id in 0..PATHS {
            let mut taught = entry(-1 - id - round as i64 * PATHS);
            taught.at_us = base;
            lab.follow(&taught);
        }
        for second in 1..=600 {
            let wave = ((second + round * 37) as f64 / 40.0).sin() * 25.0;
            lab.tick(
                base + second * SECOND,
                MID * (1.0 + wave / 10_000.0),
                0.02,
                true,
            );
        }
        for id in 0..PATHS {
            let outcome = PathOutcome::Timeout { return_bps: 3.0 };
            lab.resolve(-1 - id - round as i64 * PATHS, outcome);
        }
        lab.tick(base + 601 * SECOND, MID, 0.02, true);
        lab.finished().for_each(drop);
    }
    lab
}

#[test]
fn latency_of_one_tick_over_a_hundred_followed_paths() {
    let mut lab = taught_lab();
    for id in 0..PATHS {
        lab.follow(&entry(id));
    }
    // 100 ms ticks for 500 s: 49 of every 50 ticks only check barriers.
    let ticks = 5_000u64;
    let mut worst = 0u128;
    COUNTED.with(|counted| counted.set(true));
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    let started = Instant::now();
    for tick in 1..=ticks {
        let wave = (tick as f64 / 300.0).sin() * 20.0;
        let one = Instant::now();
        lab.tick(
            START + tick * 100_000,
            MID * (1.0 + wave / 10_000.0),
            0.02,
            true,
        );
        worst = worst.max(one.elapsed().as_nanos());
    }
    let total = started.elapsed().as_nanos();
    let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
    COUNTED.with(|counted| counted.set(false));
    assert_eq!(
        lab.open(),
        PATHS as usize,
        "the wave never reaches a barrier"
    );
    let mean = total / u128::from(ticks);
    println!(
        "exit lab: {PATHS} paths x 7 policies; mean {mean} ns/tick, worst {worst} ns/tick, \
         {} ns per path and tick, {allocations} allocation(s) in {ticks} ticks",
        mean / PATHS as u128
    );
    assert_eq!(allocations, 0, "the tick must not allocate");
    // The loop ticks every 100 ms; the lab must stay far below that.
    assert!(mean < 2_000_000, "mean {mean} ns");
    assert!(worst < 50_000_000, "worst {worst} ns");
}

#[test]
fn latency_of_the_closed_form_first_passage() {
    let rounds = 200_000u32;
    let started = Instant::now();
    let mut sum = 0.0;
    for round in 0..rounds {
        let position = 0.05 + 0.9 * f64::from(round % 97) / 97.0;
        let ratio = 0.001 + f64::from(round % 53) / 53.0;
        sum += driftless_passage(position, ratio).target;
    }
    let each = started.elapsed().as_nanos() / u128::from(rounds);
    println!("driftless first passage: {each} ns per evaluation (checksum {sum:.3})");
    assert!(sum.is_finite() && each < 100_000, "{each} ns");
}
