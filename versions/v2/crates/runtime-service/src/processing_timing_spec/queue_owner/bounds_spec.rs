//! Falsification of causal attribution; expected bounds are independent literals.
use super::spec_fixture::*;
use super::*;
#[test]
fn producer_holding_is_not_relabelled_as_receiver_residence() {
    let input = times(10, 110, 112, 113, 114, 115);
    let original = input;
    let b = derive(input).unwrap();
    range(b.producer_held, 100, 102);
    range(b.receiver_wait, 1, 4);
    range(b.post_pop, 1, 2);
    assert_eq!(input, original);
    assert!(b.quantized_clock_only);
}
#[test]
fn actual_receiver_wait_has_distinct_same_event_bounds() {
    let b = derive(times(10, 11, 12, 110, 112, 113)).unwrap();
    range(b.producer_held, 1, 2);
    range(b.receiver_wait, 98, 101);
    range(b.post_pop, 1, 3);
}
#[test]
fn after_pop_preparation_is_not_charged_to_the_channel() {
    let b = derive(times(10, 11, 12, 13, 14, 114)).unwrap();
    range(b.producer_held, 1, 2);
    range(b.receiver_wait, 1, 3);
    range(b.post_pop, 100, 101);
}
#[test]
fn pop_before_send_return_and_preconstruction_pop_start_are_valid_overlaps() {
    let b = derive(times(10, 11, 30, 8, 15, 20)).unwrap();
    range(b.producer_held, 1, 5);
    range(b.receiver_wait, 0, 4);
    range(b.post_pop, 5, 12);
    assert_eq!(
        (b.send_cpu_us, b.pop_cpu_us, b.post_pop_cpu_us),
        (Some(10), Some(10), Some(10))
    );
}
#[test]
fn missing_endpoints_are_incomplete_not_zero_duration() {
    for field in 0..3 {
        let mut t = ordinary();
        match field {
            0 => t.send = None,
            1 => t.pop = None,
            _ => t.age = None,
        }
        assert_eq!(derive(t), Err(Fault::Incomplete));
    }
}
#[test]
fn literal_age_mismatch_cannot_be_replaced_with_expected_arithmetic() {
    let mut t = ordinary();
    t.age.as_mut().unwrap().literal_us = 19;
    assert_eq!(derive(t), Err(Fault::LiteralAge));
}
#[test]
fn age_before_construction_is_a_fault_even_when_original_literal_saturates_zero() {
    let mut t = ordinary();
    t.age.as_mut().unwrap().observed.stamp.at_us = 9;
    t.age.as_mut().unwrap().literal_us = 0;
    assert_eq!(derive(t), Err(Fault::ClockOrder));
}
#[test]
fn reversed_send_or_construction_after_send_is_not_clamped() {
    let mut t = ordinary();
    t.send.as_mut().unwrap().after.stamp.at_us = 19;
    assert_eq!(derive(t), Err(Fault::ClockOrder));
    let mut t = ordinary();
    t.constructed.at_us = 21;
    assert_eq!(derive(t), Err(Fault::ClockOrder));
}
#[test]
fn reversed_pop_and_age_before_pop_end_are_faults() {
    let mut t = ordinary();
    t.pop.as_mut().unwrap().before.stamp.at_us = 28;
    assert_eq!(derive(t), Err(Fault::ClockOrder));
    let mut t = ordinary();
    t.pop.as_mut().unwrap().after.stamp.at_us = 31;
    assert_eq!(derive(t), Err(Fault::ClockOrder));
}
#[test]
fn successful_send_cannot_begin_after_the_observed_pop_completed() {
    assert_eq!(
        derive(times(10, 25, 30, 11, 20, 40)),
        Err(Fault::ClockOrder)
    );
}
#[test]
fn foreign_clock_labels_never_silently_join_the_mapper_epoch() {
    let mut t = ordinary();
    t.constructed.domain = ClockDomain::Foreign;
    assert_eq!(derive(t), Err(Fault::ClockDomain));
    let mut t = ordinary();
    t.pop.as_mut().unwrap().before.stamp.domain = ClockDomain::Foreign;
    assert_eq!(derive(t), Err(Fault::ClockDomain));
}
#[test]
fn missing_cpu_keeps_valid_wall_bounds_but_cannot_claim_zero_cpu() {
    let mut t = ordinary();
    t.send.as_mut().unwrap().after.cpu_us = None;
    let b = derive(t).unwrap();
    range(b.receiver_wait, 3, 7);
    assert_eq!(b.send_cpu_us, None);
    assert!(b.missing_cpu);
    assert_eq!((b.pop_cpu_us, b.post_pop_cpu_us), (Some(10), Some(10)));
}
#[test]
fn missing_thread_identity_makes_cpu_unavailable_without_losing_wall_points() {
    let mut t = ordinary();
    t.send.as_mut().unwrap().before.thread = None;
    let b = derive(t).unwrap();
    assert!(b.missing_thread);
    assert_eq!(b.send_cpu_us, None);
    range(b.producer_held, 10, 12);
}
#[test]
fn cpu_samples_from_different_threads_cannot_form_a_duration() {
    let mut t = ordinary();
    t.send.as_mut().unwrap().after.thread = Some(owner());
    assert_eq!(derive(t), Err(Fault::Thread));
    let mut t = ordinary();
    t.age.as_mut().unwrap().observed.thread = Some(producer());
    assert_eq!(derive(t), Err(Fault::Thread));
}
#[test]
fn backwards_cpu_is_explicit_in_each_paired_role() {
    let mut t = ordinary();
    t.send.as_mut().unwrap().after.cpu_us = Some(9);
    assert_eq!(derive(t), Err(Fault::CpuOrder));
    let mut t = ordinary();
    t.age.as_mut().unwrap().observed.cpu_us = Some(109);
    assert_eq!(derive(t), Err(Fault::CpuOrder));
}
#[test]
fn large_monotonic_values_keep_checked_subtractions_without_wrapping() {
    let z = u64::MAX;
    let b = derive(times(z - 10, z - 8, z - 6, z - 5, z - 3, z)).unwrap();
    range(b.producer_held, 2, 4);
    range(b.receiver_wait, 1, 5);
    range(b.post_pop, 3, 5);
}
#[test]
fn diagnostic_types_have_fixed_storage_and_known_short_campaign_limits() {
    assert_eq!((FLOW_CAPACITY, OWNER_WINDOW), (256, 16));
    assert!(std::mem::size_of::<Times>() <= 512);
    assert!(std::mem::size_of::<Bounds>() <= 128);
}
