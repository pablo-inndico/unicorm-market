//! Isolated controls for the actual numerical load's allocation window.
use super::*;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};

const FIXTURE: &str =
    "observation_pipeline_spec::handoff_allocation_spec::handoff_allocation_fixture";

#[test]
fn actual_numerical_allocation_window_is_release_safe() {
    diagnostic_unit_child(FIXTURE, controls);
}

#[test]
#[ignore = "only executed by the owned exact instrumentation-control child"]
fn handoff_allocation_fixture() {
    diagnostic_unit_child(FIXTURE, controls);
}

fn enabled() -> bool {
    MEASURE_HANDOFF_ALLOCATIONS.with(Cell::get)
}
fn counters() -> (usize, usize, usize) {
    (
        LOCAL_HANDOFF_ALLOCATION_CALLS.with(Cell::get),
        HANDOFF_ALLOCATION_CALLS.load(Ordering::Relaxed),
        HANDOFF_ALLOCATED_BYTES.load(Ordering::Relaxed),
    )
}

fn controls() {
    assert!(
        !enabled(),
        "positive control must start without an outer observer"
    );
    let before = counters();
    let (active, heap) = numerical_handoff_allocation_scope(|| {
        (enabled(), black_box(vec![0x5a_u8; 8192].into_boxed_slice()))
    });
    let after = counters();
    println!(
        "HANDOFF_ALLOCATION_CONTROL debug_assertions={} active={active} local_calls={} global_calls={} bytes={} restored={}",
        cfg!(debug_assertions),
        after.0 - before.0,
        after.1 - before.1,
        after.2 - before.2,
        !enabled()
    );
    assert!(active, "actual load allocation window was not armed");
    assert!(after.0 > before.0 && after.1 > before.1);
    assert!(after.2 - before.2 >= 8192);
    assert_eq!(heap.len(), 8192);
    assert!(heap.iter().all(|&b| b == 0x5a));
    assert!(!enabled());
    drop(black_box(heap));

    let before = counters();
    let returned = numerical_handoff_allocation_scope(|| (enabled(), black_box(7_u64)));
    let after = counters();
    assert_eq!(returned, (true, 7));
    assert_eq!(
        after, before,
        "zero operation must not fabricate allocation"
    );
    assert!(!enabled());
    restoration(false);
    let _ = count_local_handoff_allocations(|| restoration(true));
    assert!(
        !enabled(),
        "prior-state fixture must restore the outer disabled state"
    );
    println!(
        "HANDOFF_ALLOCATION_CONTROL zero_calls_bytes=0 return_value=7 prior_false_true_normal_unwind_restored=true"
    );
}

fn restoration(prior: bool) {
    assert_eq!(enabled(), prior);
    let returned = numerical_handoff_allocation_scope(|| (enabled(), black_box(19_u64)));
    assert_eq!(returned, (true, 19));
    assert_eq!(enabled(), prior);
    let failed = catch_unwind(AssertUnwindSafe(|| {
        numerical_handoff_allocation_scope(|| panic!("controlled measured-window unwind"));
    }));
    let restored = enabled();
    assert!(failed.is_err());
    assert_eq!(
        restored, prior,
        "unwind must restore the exact prior TLS state"
    );
}
