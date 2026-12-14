//! Separately instrumented actual-source profiles; neither qualifies the failed load.
use super::*;
use crate::observation_pipeline_spec::processing_timing_spec::{actual_owner, body_owner as body};

pub(super) fn report(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    view: &body::View,
    facts: u64,
    peers: u64,
) {
    println!("F3_BODY_VIEW={view:?}");
    assert!(
        !view.poisoned && !view.saturated && view.busy == 0,
        "unavailable/partial body recorder"
    );
    let data = view
        .data
        .expect("closed owner must permit diagnostic snapshot");
    assert_eq!(
        data.settings_identity,
        (settings.revision(), settings.fingerprint())
    );
    assert!(data.pending.is_none(), "unclosed body witness");
    assert_eq!((data.observed[0], data.complete_by_kind[0]), (facts, facts));
    assert_eq!((data.observed[2], data.complete_by_kind[2]), (peers, peers));
    assert_eq!(
        (data.incomplete_by_kind[0], data.incomplete_by_kind[2]),
        (0, 0)
    );
    assert_eq!(
        data.flags & !body::INCOMPLETE,
        0,
        "body scope/clock/CPU failure"
    );
    assert_eq!(data.started, data.parent_completed);
    for (rank, rows) in [
        ("wall", data.worst_wall),
        ("cpu", data.worst_cpu),
        ("queue", data.worst_queue),
    ] {
        for row in rows.into_iter().flatten() {
            let scope = row.scope.unwrap();
            assert!(row.body_wall_us.is_some() && row.enclosing_cpu_us.is_some());
            assert_eq!(row.completed_ordinal, scope.before_ordinal.checked_add(1));
            assert!(row.enclosing_wall_us.is_some() && row.witness_serial > 0);
            println!("F3_BODY_SAMPLE=rank={rank};record={row:?}");
        }
    }
    println!(
        "F3_BODY_COVERAGE=reported={facts};trades={peers};quality_complete={};quality_incomplete={};flags={};qualification=false;body_wall_is_original_telemetry=true;cpu_interval_encloses_body=true;phase_probes_included=true;native_zero_is_unreported=true",
        data.complete_by_kind[1], data.incomplete_by_kind[1], data.flags
    );
}

fn run(long: bool) {
    assert!(!cfg!(debug_assertions));
    assert!(std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none());
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measurement.0);
    let mut f = ObservationPipeline::top_position_async_body_witness_fixture();
    let started = Instant::now();
    let (ticks, cadence_us, seconds, peer_every) = if long {
        (600, 100_000, 60, 10)
    } else {
        (60, 50_000, 3, 20)
    };
    let (mut count, mut peers, mut missed, mut max_late) = (0, 0, 0, 0);
    for tick in 0..ticks {
        let deadline = started + Duration::from_micros(tick * cadence_us);
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        let late = Instant::now()
            .saturating_duration_since(deadline)
            .as_micros();
        max_late = max_late.max(late);
        missed += u64::from(late >= u128::from(cadence_us));
        for _ in 0..(1 + usize::from(long && (300..350).contains(&tick))) {
            f.emit(if count % 2 == 0 { 4.0 } else { 5.0 });
            count += 1;
        }
        if tick % peer_every == peer_every - 1 {
            f.peer();
            peers += 1;
        }
    }
    if let Some(wait) =
        (started + Duration::from_secs(seconds)).checked_duration_since(Instant::now())
    {
        std::thread::sleep(wait);
    }
    let facts = count + 2;
    let snapshot = f.drain(facts, peers);
    let live = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    let (drop_us, receipt_us) = f.finish();
    let view = body::snapshot().expect("explicitly configured body context");
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    drop(measurement);
    println!(
        "F3_BODY_PROFILE=long={long};real_elapsed_us={};stress={count};seeds=2;peers={peers};ticks={ticks};missed_periods={missed};max_late_us={max_late};per_tick_drain=false;drop_wall_us={drop_us};receipt_wait_us={receipt_us};qualification=false",
        started.elapsed().as_micros()
    );
    for index in [
        usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1),
        0,
    ] {
        let family = &snapshot.families[index];
        println!(
            "F3_BODY_FAMILY=family={:?};observed={};lost={};queue_max_us={};item_body_max_us={}",
            family.family,
            family.observed,
            family.lost,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    report(&f.settings, &view, facts, peers);
    let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
    let static_charge = body::STORAGE_BYTES + actual_owner::STORAGE_BYTES;
    println!(
        "F3_BODY_MEMORY=requested_live={live};requested_high={high};native_fixed_and_stacks={};diagnostic_static={static_charge};process_rss=false;auxiliary_native_stacks_excluded=true",
        fixed + stacks
    );
    assert!(live + fixed + stacks + static_charge < 64 * 1024 * 1024);
    assert!(high + fixed + stacks + static_charge < 96 * 1024 * 1024);
    assert_eq!((count, peers), if long { (650, 60) } else { (60, 3) });
    assert_eq!(
        missed, 0,
        "scheduled periods missed; no catch-up qualification"
    );
    f.verify(&snapshot, facts, peers);
}
#[test]
#[ignore = "first short actual-body witness; exact source/artifact/resource admission"]
fn short_actual_body_witness_keeps_same_event_cpu_identity_and_parent_completion() {
    run(false);
}

#[test]
#[ignore = "instrumented original-profile diagnosis only; not standard load qualification"]
fn original_profile_body_witness_reports_actual_slow_event_without_qualifying_async() {
    run(true);
}
