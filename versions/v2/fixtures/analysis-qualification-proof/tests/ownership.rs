#[path = "ownership/meter.rs"]
mod meter;
use analysis_qualification_proof::*;
use meter::*;
use std::alloc::{GlobalAlloc, Layout};
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
static COUNTS: Counts = Counts::new();
#[global_allocator]
static ALLOCATOR: Meter<'static> = Meter(&COUNTS);
#[test]
fn allocator_counts_successful_grow_shrink_and_failed_resize_without_resetting_live() {
    let counts = Counts::new();
    let meter = Meter(&counts);
    let small = Layout::from_size_align(64, 8).unwrap();
    unsafe {
        let p = meter.alloc(small);
        assert!(!p.is_null());
        assert_eq!(counts.live(), 64);
        counts.reset_peak();
        assert_eq!(counts.peak(), 64);
        let p = meter.realloc(p, small, 128);
        assert!(!p.is_null());
        assert_eq!(counts.live(), 128);
        let p = meter.realloc(p, Layout::from_size_align(128, 8).unwrap(), 32);
        assert!(!p.is_null());
        assert_eq!(counts.live(), 32);
        let failed = meter.realloc_using(
            p,
            Layout::from_size_align(32, 8).unwrap(),
            4096,
            |_, _, _| std::ptr::null_mut(),
        );
        assert!(failed.is_null());
        assert_eq!(counts.live(), 32);
        assert_eq!(counts.peak(), 128);
        meter.dealloc(p, Layout::from_size_align(32, 8).unwrap());
        assert_eq!(counts.live(), 0);
    }
}
#[test]
fn coupled_downstream_owners_fit_ledgers_and_retire_without_heap_or_lease_growth() {
    let w = World::new();
    let original = w.current();
    let baseline = COUNTS.live();
    COUNTS.reset_peak();
    let mut max_requested = 0;
    for _ in 0..128 {
        let d = w.delivery(0);
        let weak_request = Arc::downgrade(&d.request);
        let weak_handoff = Arc::downgrade(&d.handoff);
        let p = FrozenStudyProtocol::v1(
            w.native.settings.clone(),
            d.context.as_of_us,
            MAX_EVALUATION_BYTES,
        )
        .unwrap();
        let mut study = StatisticalStudy::new(p).unwrap();
        study
            .capture_origin(d.request.source.input.clone(), &d.context)
            .unwrap();
        let online = w.online_bytes() + d.handoff.requested_bytes();
        let research = study.requested_bytes().unwrap();
        assert!(online <= ANALYSIS_TOTAL_BYTES && research <= MAX_EVALUATION_BYTES);
        max_requested = max_requested.max(research + d.handoff.requested_bytes());
        drop(study);
        drop(d);
        assert!(weak_request.upgrade().is_none());
        assert!(weak_handoff.upgrade().is_none());
    }
    let after = COUNTS.live();
    let peak = COUNTS.peak();
    let added_peak = peak.saturating_sub(baseline);
    assert!(Arc::ptr_eq(&original, &w.current()));
    assert!(
        after <= baseline + 4096,
        "new owned heap remained:baseline={baseline} after={after}"
    );
    assert!(
        added_peak <= max_requested,
        "observed heap exceeds conservative new-owner ledger"
    );
    println!(
        "QUALIFICATION_HEAP cycles=128 baseline_live_bytes={baseline} final_live_bytes={after} added_peak_requested_bytes={added_peak} conservative_downstream_ledger_bytes={max_requested} rss_measured=false stacks_measured=false"
    );
}
