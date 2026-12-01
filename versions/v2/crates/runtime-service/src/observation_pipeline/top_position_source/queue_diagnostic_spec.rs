//! Controlled short queue causality, never standard performance qualification.
use super::*;
use crate::observation_pipeline_spec::processing_timing_spec::queue_owner::{self as q, Mode};
struct Release;
impl Drop for Release {
    fn drop(&mut self) {
        q::release();
    }
}
fn run(mode: Mode) {
    assert!(!cfg!(debug_assertions));
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measurement.0);
    let mut f = ObservationPipeline::top_position_async_queue_witness_fixture(mode);
    let _release = Release;
    let started = Instant::now();
    let (mut missed, mut max_late) = (0, 0);
    let (facts, peers) = if mode == Mode::Off {
        for tick in 0..60_u64 {
            let deadline = started + Duration::from_micros(tick * 50_000);
            if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            let late = Instant::now()
                .saturating_duration_since(deadline)
                .as_micros();
            missed += u64::from(late >= 50_000);
            max_late = max_late.max(late);
            f.emit(if tick % 2 == 0 { 4.0 } else { 5.0 });
            if tick % 20 == 19 {
                f.peer();
            }
        }
        if let Some(wait) =
            (started + Duration::from_secs(3)).checked_duration_since(Instant::now())
        {
            std::thread::sleep(wait);
        }
        (62, 3)
    } else {
        q::arm();
        f.emit(4.0);
        f.peer();
        (3, 1)
    };
    let snapshot = f.drain(facts, peers);
    let live = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    let (drop_us, receipt_us) = f.finish();
    let view = q::snapshot().expect("explicit queue context");
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    drop(measurement);
    println!(
        "F3_QUEUE_PROFILE=mode={mode:?};facts={facts};peers={peers};real_elapsed_us={};drop_wall_us={drop_us};receipt_wait_us={receipt_us};qualification=false;missed_periods={missed};max_late_us={max_late};fixed_slots=256;owner_window=16;quantized_clock=true",
        started.elapsed().as_micros()
    );
    println!("F3_QUEUE_VIEW={view:?}");
    let data = view.data.expect("closed workers permit bounded snapshot");
    let target = view
        .target
        .expect("actual reported request3 has matching send/pop/age");
    println!("F3_QUEUE_TARGET={target:?}");
    for (kind, rows) in data.worst.iter().enumerate() {
        for (rank, row) in rows.iter().enumerate() {
            println!("F3_QUEUE_SAMPLE=kind={kind};rank={rank};record={row:?}");
        }
    }
    let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
    println!(
        "F3_QUEUE_MEMORY=requested_live={live};requested_high={high};native_fixed_and_stacks={};diagnostic_static={};state_heap_counted_in_requested=true;process_rss=false;auxiliary_native_stacks_excluded=true",
        fixed + stacks,
        q::STORAGE_BYTES
    );
    assert!(live + fixed + stacks + q::STORAGE_BYTES < 64 * 1024 * 1024);
    assert!(high + fixed + stacks + q::STORAGE_BYTES < 96 * 1024 * 1024);
    assert!(!view.poisoned && !view.saturated && view.bad_scope == 0);
    assert_eq!(view.capture_lost, 0, "diagnostic capture lost an event");
    assert!(!view.capture_disconnected);
    assert!(!view.control.timed_out);
    assert_eq!(view.control.mode, mode);
    assert_eq!(
        target.age.literal_us,
        target.age.observed.stamp.at_us - target.key.constructed.at_us
    );
    assert!(target.owner.total > 0);
    assert!(target.bounds.quantized_clock_only);
    assert_eq!(view.control.queued.unwrap().key, target.key);
    if mode != Mode::Off {
        assert!(view.control.armed);
        let before = view.control.pause_before.unwrap();
        let after = view.control.pause_after.unwrap();
        assert!(after.stamp.at_us >= before.stamp.at_us + 2000);
        match mode {
            Mode::ProducerHeld => assert!(target.bounds.producer_held.lower_us >= 2000),
            Mode::ReceiverHeld => {
                assert!(view.control.owner_parked);
                assert!(
                    view.control.queued.unwrap().after_actual_ok.stamp.at_us <= before.stamp.at_us
                );
                assert!(target.bounds.receiver_wait.lower_us >= 2000);
            }
            Mode::PopBeforeReturn => assert!(
                target.accepted.span.after.stamp.at_us >= target.age.observed.stamp.at_us + 2000
            ),
            Mode::Off => unreachable!(),
        }
    }
    println!(
        "F3_QUEUE_COVERAGE=events={};matched={};pending={};faulted={};trace_busy={};owner_dropped={};observed_ages={};actual_age_max_us={:?};complete_coverage={};qualification=false",
        data.events,
        data.matched,
        data.pending,
        data.faulted,
        view.busy,
        view.owner_dropped,
        view.observed_ages,
        view.actual_age_max_us,
        view.busy == 0
            && view.owner_dropped == 0
            && view.capture_lost == 0
            && !view.capture_disconnected
            && data.pending == 0
            && data.first_fault.is_none()
            && data.matched as u64 == view.observed_ages
            && data.cpu_complete == data.matched
    );
    if mode == Mode::Off {
        assert!(started.elapsed() >= Duration::from_secs(3));
        assert_eq!(missed, 0, "passive producer missed its50ms period");
        assert_eq!((view.busy, view.owner_dropped), (0, 0));
        assert!(data.first_fault.is_none() && data.pending == 0 && data.faulted == 0);
        assert_eq!(data.by_kind[0] as u64, facts);
        assert_eq!(data.matched as u64, view.observed_ages);
        assert_eq!(data.cpu_complete, data.matched);
    }
    f.verify(&snapshot, facts, peers);
}
#[test]
#[ignore = "separately admitted real-boundary producer-held characterization"]
fn producer_holding_is_distinct_from_receiver_wait_in_actual_queue() {
    run(Mode::ProducerHeld);
}
#[test]
#[ignore = "separately admitted receiver-before-pop characterization"]
fn receiver_wait_starts_with_a_proven_queued_target_before_actual_pop() {
    run(Mode::ReceiverHeld);
}
#[test]
#[ignore = "separately admitted observed pop-before-return race characterization"]
fn pop_and_age_can_precede_the_observed_send_return_without_false_clock_fault() {
    run(Mode::PopBeforeReturn);
}
#[test]
#[ignore = "separately admitted passive3s source/queue/owner closure proof"]
fn passive_short_queue_context_keeps_original_source_facts_and_bounds() {
    run(Mode::Off);
}
