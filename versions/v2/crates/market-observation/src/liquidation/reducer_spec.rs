use super::*;
use crate::{LimitationCode as L, liquidation_spec::fact};
use LiquidationApplyOutcome::*;
use LiquidationOrderSide::{Buy, Sell};

fn input(
    r: u64,
    side: LiquidationOrderSide,
    amount: f64,
) -> (LiquidationDetails, ObservationHeader) {
    let (mut d, mut h) = fact();
    d.trade_time_us = r - 1;
    d.side = side;
    d.average_price = amount;
    d.original_quantity = 1.0;
    d.filled_quantity = if amount == 0.0 { 0.0 } else { 1.0 };
    d.last_filled_quantity = d.filled_quantity;
    h.sample.event_time_us = r;
    h.sample.receive_time_us = r;
    (d, h)
}
fn add(
    r: &mut LiquidationReducer,
    at: u64,
    side: LiquidationOrderSide,
    amount: f64,
) -> LiquidationApplyOutcome {
    let (d, h) = input(at, side, amount);
    r.apply(d, h)
}

#[test]
fn sides_share_received_span_and_never_claim_complete_volume() {
    let mut r = LiquidationReducer::new(10_000_000, 10).unwrap();
    assert_eq!(add(&mut r, 1_000_000, Sell, 200.0), Applied);
    assert_eq!(r.view().sides[1].notional, Some(200.0));
    assert_eq!(r.view().sides[1].intensity, None);
    assert_eq!(r.view().sides[0].notional, None);
    assert_eq!(add(&mut r, 3_000_000, Buy, 300.0), Applied);
    let v = r.view();
    assert_eq!(v.covered_span_us, 2_000_000);
    assert_eq!(v.rate_basis, LiquidationRateBasis::ReceivedSnapshotSpan);
    assert_eq!(v.formula_version, 1);
    assert_eq!(v.sides[0].side, Buy);
    assert_eq!(v.sides[0].intensity, Some(150.0));
    assert_eq!(v.sides[1].side, Sell);
    assert_eq!(v.sides[1].intensity, Some(100.0));
    assert_eq!(v.availability, ObservationAvailability::Partial);
    assert!(v.limitations.contains(L::PartialProviderCoverage));
    assert!(
        v.sides
            .iter()
            .all(|s| s.limitations.contains(L::PartialProviderCoverage))
    );
}

#[test]
fn repeated_equal_timestamps_are_not_deduplicated_and_zero_span_is_unavailable() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    for _ in 0..3 {
        assert_eq!(add(&mut r, 10, Buy, 2.0), Applied);
    }
    let v = r.view();
    assert_eq!(v.retained_samples, 3);
    assert_eq!(v.sides[0].notional, Some(6.0));
    assert_eq!(v.sides[0].intensity, None);
    assert!(v.sides[0].limitations.contains(L::ZeroDenominator));
    assert_eq!(v.sides[1].notional, None);
    r.reset();
    add(&mut r, 10, Sell, 0.0);
    add(&mut r, 20, Buy, 1.0);
    assert_eq!(r.view().sides[1].notional, Some(0.0));
    assert_eq!(r.view().sides[1].intensity, Some(0.0));
}

#[test]
fn partial_provider_coverage_is_present_even_before_first_sample() {
    let r = LiquidationReducer::new(100, 4).unwrap();
    assert!(r.view().limitations.contains(L::PartialProviderCoverage));
}

#[test]
fn timer_expires_exact_left_boundary_and_never_stretches_span_through_silence() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    add(&mut r, 10, Buy, 2.0);
    add(&mut r, 20, Buy, 3.0);
    assert!(r.advance(100));
    assert_eq!(r.view().covered_span_us, 10);
    assert!(r.advance(110));
    assert_eq!(r.view().retained_samples, 1);
    assert_eq!(r.view().sides[0].notional, Some(3.0));
    assert_eq!(r.view().covered_span_us, 0);
    assert!(r.advance(120));
    assert_eq!(r.view().retained_samples, 0);
    assert_eq!(r.view().sides[0].notional, None);
    assert_eq!(r.view().availability, ObservationAvailability::Stale);
}

#[test]
fn queued_input_after_timer_is_accepted_without_rewinding_assessment() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    add(&mut r, 100, Buy, 2.0);
    r.advance(150);
    assert_eq!(add(&mut r, 125, Sell, 3.0), Applied);
    assert_eq!(r.view().assessed_at_us, 150);
    assert_eq!(r.view().covered_span_us, 25);
    let old = r.view();
    assert_eq!(add(&mut r, 124, Buy, 8.0), RejectedOrder);
    assert!(!r.advance(149));
    assert_eq!(r.view(), old);
    r.advance(300);
    assert_eq!(add(&mut r, 200, Buy, 8.0), RejectedExpired);
    assert_eq!(r.view().retained_samples, 0);
}

#[test]
fn delayed_loss_changes_no_count_span_or_input_order_and_survives_eviction() {
    let mut r = LiquidationReducer::new(100, 2).unwrap();
    add(&mut r, 100, Buy, 2.0);
    add(&mut r, 130, Sell, 3.0);
    let before = r.view();
    let source = before.source.unwrap();
    assert!(!r.record_loss(source, 1000));
    assert_eq!(
        r.view(),
        before,
        "future loss must not advance assessment or evict rows"
    );
    assert!(r.record_loss(source, 120));
    let v = r.view();
    assert_eq!(v.retained_samples, 2);
    assert_eq!(v.covered_span_us, 30);
    assert_eq!(v.last_input_receive_time_us, Some(130));
    assert!(v.limitations.contains(L::AdmissionLoss));
    assert_eq!(v.sides[0].notional, None);
    assert_eq!(add(&mut r, 140, Buy, 4.0), AppliedCapacityLoss);
    r.advance(200);
    assert!(!r.view().limitations.contains(L::ReducerCapacityLoss));
    assert!(r.view().limitations.contains(L::AdmissionLoss));
    r.advance(220);
    assert!(!r.view().limitations.contains(L::AdmissionLoss));
    assert_eq!(r.view().sides[0].notional, Some(4.0));
}

#[test]
fn invalid_average_revokes_bound_values_but_cold_invalid_does_not_bind() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    let (mut d, h) = input(10, Buy, 2.0);
    d.average_price = f64::NAN;
    let cold = r.view();
    assert_eq!(r.apply(d, h), RejectedInvalid);
    assert_eq!(r.view(), cold);
    add(&mut r, 20, Buy, 3.0);
    assert_eq!(
        r.apply(
            d,
            ObservationHeader {
                sample: crate::ProviderSampleIdentity {
                    receive_time_us: 30,
                    event_time_us: 30,
                    ..h.sample
                },
                ..h
            }
        ),
        RejectedInvalid
    );
    assert!(r.view().limitations.contains(L::InvalidProviderValue));
    assert_eq!(r.view().sides[0].notional, None);
    add(&mut r, 40, Buy, 4.0);
    r.advance(130);
    assert_eq!(r.view().sides[0].notional, Some(4.0));
}

#[test]
fn all_input_quality_is_reversible_and_foreign_identity_cannot_mutate_state() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    add(&mut r, 10, Buy, 2.0);
    let (d, mut h) = input(20, Sell, 3.0);
    h.limitations.insert(L::SourceUnavailable);
    assert_eq!(r.apply(d, h), Applied);
    assert_eq!(r.view().sides[0].notional, None);
    let before = r.view();
    h.sample.source.source_generation += 1;
    assert_eq!(r.apply(d, h), RejectedIdentity);
    assert!(!r.record_loss(h.sample.source, 20));
    assert_eq!(r.view(), before);
    add(&mut r, 30, Buy, 4.0);
    r.advance(120);
    assert_eq!(r.view().sides[0].notional, Some(4.0));
    r.reset();
    assert_eq!(r.view().source, None);
    assert_eq!(r.view().availability, ObservationAvailability::Warming);
}

#[test]
fn overflowing_product_is_a_gap_not_a_synthetic_snapshot() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    add(&mut r, 10, Buy, 2.0);
    let (mut d, h) = input(110, Sell, f64::MAX);
    d.original_quantity = f64::MAX;
    d.filled_quantity = f64::MAX;
    assert_eq!(r.apply(d, h), RejectedArithmetic);
    let v = r.view();
    assert_eq!(v.retained_samples, 0);
    assert_eq!(v.covered_span_us, 0);
    assert_eq!(v.first_receive_time_us, None);
    assert!(v.limitations.contains(L::ArithmeticOverflow));
    add(&mut r, 120, Buy, 3.0);
    assert_eq!(r.view().retained_samples, 1);
    assert_eq!(r.view().covered_span_us, 0);
    r.advance(210);
    assert_eq!(r.view().sides[0].notional, Some(3.0));
}

#[test]
fn sum_overflow_and_extreme_cancellation_recover_on_expiry() {
    let mut r = LiquidationReducer::new(100, 4).unwrap();
    add(&mut r, 10, Buy, f64::MAX);
    add(&mut r, 20, Buy, f64::MAX);
    assert_eq!(r.view().sides[0].notional, None);
    assert!(
        r.view().sides[0]
            .limitations
            .contains(L::ArithmeticOverflow)
    );
    r.advance(110);
    assert_eq!(r.view().sides[0].notional, Some(f64::MAX));
    r.reset();
    add(&mut r, 10, Sell, f64::MAX);
    add(&mut r, 20, Sell, f64::from_bits(1));
    r.advance(110);
    assert_eq!(r.view().sides[1].notional.map(f64::to_bits), Some(1));
}

#[test]
fn maximum_timestamp_gap_expires_by_age_without_saturated_deadlines() {
    let mut r = LiquidationReducer::new(10, 2).unwrap();
    add(&mut r, u64::MAX - 10, Buy, 2.0);
    let s = r.view().source.unwrap();
    assert!(r.record_loss(s, u64::MAX - 10));
    add(&mut r, u64::MAX - 5, Sell, 3.0);
    r.advance(u64::MAX);
    assert!(!r.view().limitations.contains(L::AdmissionLoss));
    assert_eq!(r.view().sides[1].notional, Some(3.0));
    assert_eq!(r.view().retained_samples, 1);
}

struct Allocator;
thread_local! {
    static TRACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ALLOCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
unsafe impl std::alloc::GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = TRACK.try_with(|t| {
            if t.get() {
                ALLOCS.with(|n| n.set(n.get() + 1));
            }
        });
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[test]
fn declared_capacity_is_enforced_without_allocating_during_apply_advance_or_view() {
    assert!(LiquidationReducer::new(0, 1).is_none());
    assert!(LiquidationReducer::new(1, 0).is_none());
    assert!(LiquidationReducer::new(1, MAX_LIQUIDATION_SAMPLES + 1).is_none());
    let large = LiquidationReducer::new(100, MAX_LIQUIDATION_SAMPLES).unwrap();
    assert_eq!(std::mem::size_of::<Contribution>(), 32);
    println!(
        "row_bytes={} shell_bytes={} maximum_row_allocation_bytes={}",
        std::mem::size_of::<Contribution>(),
        std::mem::size_of_val(&large),
        large.retained_allocation_bytes()
    );
    assert!(large.retained_allocation_bytes() >= 32 * MAX_LIQUIDATION_SAMPLES);
    assert!(std::mem::size_of_val(&large) < 4096);
    let mut r = LiquidationReducer::new(100, 2).unwrap();
    let bytes = r.retained_allocation_bytes();
    ALLOCS.with(|n| n.set(0));
    TRACK.with(|t| t.set(true));
    for time in 10..1000 {
        add(&mut r, time, Buy, 2.0);
        r.advance(time);
        std::hint::black_box(r.view());
    }
    TRACK.with(|t| t.set(false));
    assert_eq!(ALLOCS.with(|n| n.get()), 0);
    assert_eq!(r.retained_allocation_bytes(), bytes);
    assert_eq!(r.view().retained_samples, 2);
}
