//! Pure arithmetic profile; not a native continuation or whole-runtime workload.
use super::*;
use std::time::Instant;

fn input(n: u64) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence: n,
        receive_time_us: n,
        total_quantity: 1.0,
        non_rpi_quantity: Some(0.5),
    }
}
fn latency(name: &str, samples: &mut [u64]) {
    samples.sort_unstable();
    let p95 = samples[(samples.len() - 1) * 95 / 100];
    let p99 = samples[(samples.len() - 1) * 99 / 100];
    let max = *samples.last().unwrap();
    println!(
        "RPI_EXACT_LATENCY=phase={name};count={};p95_ns={p95};p99_ns={p99};max_ns={max};scope=apply_and_snapshot",
        samples.len()
    );
    assert!(p95 < 1_000_000, "{name} p95 {p95}ns");
    assert!(p99 < 2_000_000, "{name} p99 {p99}ns");
    assert!(max < 5_000_000, "{name} max {max}ns");
}

#[test]
#[ignore = "isolated release-only current exact arithmetic; requires fresh execution eligibility"]
fn exact_arithmetic_at_maximum_capacity_respects_original_processing_budgets() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    let capacity = backing::MAX_PROFILE;
    let mut steady = Vec::with_capacity(5000);
    let mut eviction = Vec::with_capacity(5000);
    let mut r = RpiExecutedReducer::new(1_000_000, capacity).unwrap();
    let mut n = 0_u64;
    while n < capacity as u64 / 2 {
        n += 1;
        r.apply(input(n));
    }
    for _ in 0..5000 {
        n += 1;
        let begin = Instant::now();
        let outcome = r.apply(input(n));
        let snapshot = r.snapshot();
        steady.push(u64::try_from(begin.elapsed().as_nanos()).unwrap());
        assert_eq!(outcome, RpiReducerOutcome::Applied);
        assert_eq!(snapshot.total_quantity, n as f64);
        assert_eq!(snapshot.quantity.value, Some(n as f64 / 2.0));
        assert_eq!(snapshot.share.value, Some(0.5));
    }
    while n < capacity as u64 {
        n += 1;
        r.apply(input(n));
    }
    for _ in 0..5000 {
        n += 1;
        let begin = Instant::now();
        let outcome = r.apply(input(n));
        let snapshot = r.snapshot();
        eviction.push(u64::try_from(begin.elapsed().as_nanos()).unwrap());
        assert_eq!(outcome, RpiReducerOutcome::Applied);
        assert_eq!(snapshot.retained_samples, capacity);
        assert_eq!(snapshot.total_quantity, capacity as f64);
        assert_eq!(snapshot.quantity.value, None);
        assert!(
            snapshot
                .quantity
                .limitations
                .contains(LimitationCode::ReducerCapacityLoss)
        );
    }
    println!(
        "RPI_EXACT_STATE=capacity={capacity};arithmetic_struct_bytes={};two_word_arrays_bytes=544;header_bytes={};setup_in_latency=false;heap_and_rss_measured=false;expiry_complexity=inherited_linear_in_expired_rows",
        std::mem::size_of::<arithmetic::ArithmeticState>(),
        std::mem::size_of::<continuation::RpiContinuationHeader>()
    );
    latency("steady", &mut steady);
    latency("capacity_eviction", &mut eviction);
}
