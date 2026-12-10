//! Timestamp-only observation arm: CPU is unavailable, never represented as zero.
use super::*;
use crate::observation_pipeline_spec::processing_timing_spec::queue_owner as q;
fn run(seconds: u64) {
    assert!(!cfg!(debug_assertions));
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measurement.0);
    let mut f = ObservationPipeline::top_position_async_queue_wall_fixture();
    let started = Instant::now();
    let (mut count, mut peers, mut missed, mut max_late) = (0, 0, 0, 0);
    for tick in 0..seconds * 10 {
        let deadline = started + Duration::from_micros(tick * 100_000);
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        let late = Instant::now()
            .saturating_duration_since(deadline)
            .as_micros();
        max_late = max_late.max(late);
        missed += u64::from(late >= 100_000);
        for _ in 0..(1 + usize::from(seconds == 60 && (300..350).contains(&tick))) {
            f.emit(4.0 + f64::from(u8::try_from(count % 2).unwrap()));
            count += 1;
        }
        if tick % 10 == 9 {
            f.peer();
            peers += 1;
        }
    }
    if let Some(wait) =
        (started + Duration::from_secs(seconds)).checked_duration_since(Instant::now())
    {
        std::thread::sleep(wait);
    }
    let snapshot = f.drain(count + 2, peers);
    let live = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    let (drop_us, receipt_us) = f.finish();
    let actual_elapsed = started.elapsed().as_micros();
    let view = q::snapshot().expect("explicit sustained queue context");
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    drop(measurement);
    println!(
        "F3_QUEUE_WALL=fixture_transport=true;qualification=false;seconds={seconds};ticks={};stress={count};facts={};peers={peers};missed={missed};max_late_us={max_late};real_elapsed_us={actual_elapsed};drop_us={drop_us};receipt_us={receipt_us};flow_slots={};event_slots={};correlation=cold_after_actual_joins",
        seconds * 10,
        count + 2,
        q::CAMPAIGN_FLOW_CAPACITY,
        q::CAMPAIGN_EVENT_CAPACITY
    );
    println!(
        "F3_QUEUE_WALL_FLAGS=busy={};owner_dropped={};capture_lost={};capture_disconnected={};scope_errors={};poisoned={};saturated={};actual_ages={};literal_max_us={:?}",
        view.busy,
        view.owner_dropped,
        view.capture_lost,
        view.capture_disconnected,
        view.bad_scope,
        view.poisoned,
        view.saturated,
        view.observed_ages,
        view.actual_age_max_us
    );
    let data = view.data.expect("complete cold locks and checked summary");
    let target = view.target.expect("same-key actual request3 retained");
    assert_eq!(view.clock_mode, q::ClockMode::WallOnly);
    assert_cpu_unavailable(&target);
    println!("F3_QUEUE_WALL_TARGET={target:?}");
    for (kind, rows) in data.worst.iter().enumerate() {
        for (rank, record) in rows.iter().enumerate() {
            if let Some(record) = record {
                assert_cpu_unavailable(record);
            }
            println!("F3_QUEUE_WALL_MAX=kind={kind};rank={rank};record={record:?}");
        }
    }
    let wall_complete = view.busy == 0
        && view.owner_dropped == 0
        && view.capture_lost == 0
        && !view.capture_disconnected
        && view.bad_scope == 0
        && !view.poisoned
        && !view.saturated
        && data.pending == 0
        && data.first_fault.is_none()
        && data.faulted == 0
        && data.matched as u64 == view.observed_ages
        && data.cpu_complete == 0;
    println!(
        "F3_QUEUE_WALL_COVERAGE=events={};occupied={};matched={};pending={};faulted={};rejected={};reported={};quality={};cpu_complete={};wall_complete={wall_complete};cpu_state=UNAVAILABLE_BY_PROFILE",
        data.events,
        data.occupied,
        data.matched,
        data.pending,
        data.faulted,
        data.rejected,
        data.by_kind[0],
        data.by_kind[1],
        data.cpu_complete
    );
    for index in [
        usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1),
        0,
    ] {
        let family = &snapshot.families[index];
        println!(
            "F3_QUEUE_WALL_SNAPSHOT=family={:?};observed={};lost={};queue_max_us={};body_max_us={};window=before_shutdown",
            family.family,
            family.observed,
            family.lost,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
    let charge = fixed
        .checked_add(stacks)
        .unwrap()
        .checked_add(q::STORAGE_BYTES)
        .unwrap();
    println!(
        "F3_QUEUE_WALL_MEMORY=requested_live={live};requested_high={high};native_and_static={charge};channel_and_shard_heap_in_requested=true;initial512_replacement_peak_in_high=true;process_rss=false;auxiliary_native_stacks_excluded=true"
    );
    assert!(live.checked_add(charge).unwrap() < 64 * 1024 * 1024);
    assert!(high.checked_add(charge).unwrap() < 96 * 1024 * 1024);
    assert!(actual_elapsed >= u128::from(seconds) * 1_000_000);
    assert_eq!(
        (count, peers),
        if seconds == 60 { (650, 60) } else { (30, 3) }
    );
    assert_eq!(missed, 0, "driver missed its original100ms schedule");
    assert!(
        wall_complete,
        "incomplete wall traces cannot certify queue causality"
    );
    assert_eq!(data.by_kind[0] as u64, count + 2);
    assert!(target.owner.total > 0 && target.bounds.quantized_clock_only);
    assert_eq!(
        data.observed_age_max.map(|(_, a)| a.literal_us),
        view.actual_age_max_us
    );
    f.verify(&snapshot, count + 2, peers);
}
#[test]
#[ignore = "separately admitted3s timestamp-only calibration"]
fn timestamp_only_queue_profile_calibration_retains_wall_coverage() {
    run(3);
}
#[test]
#[ignore = "separately admitted ONE60s timestamp-only arm; outcomes declared before run"]
fn timestamp_only_queue_profile_60_seconds_captures_original_gate_outcomes() {
    run(60);
}

fn assert_cpu_unavailable(r: &q::Record) {
    assert!(r.bounds.missing_cpu && !r.bounds.missing_thread);
    assert_eq!(
        (
            r.bounds.send_cpu_us,
            r.bounds.pop_cpu_us,
            r.bounds.post_pop_cpu_us
        ),
        (None, None, None)
    );
    for p in [
        r.accepted.span.before,
        r.accepted.span.after,
        r.pop.before,
        r.pop.after,
        r.age.observed,
    ] {
        assert!(p.cpu_us.is_none() && p.thread.is_some());
    }
    assert!(
        r.owner
            .marks
            .iter()
            .flatten()
            .all(|m| m.point.cpu_us.is_none())
    );
}
