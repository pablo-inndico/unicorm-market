//! Paired driver phases; original cadence and owner gates remain unchanged.
use super::*;
use crate::observation_pipeline_spec::processing_timing_spec::{
    actual_owner, body_owner as body, driver,
};
fn point(origin: &Instant) -> driver::Point {
    let cpu_us = actual_owner::cpu_now();
    driver::Point {
        wall_us: u64::try_from(origin.elapsed().as_micros()).expect("driver clock overflow"),
        cpu_us,
    }
}
#[derive(Clone, Copy, Debug)]
struct GateRecord {
    tick: u64,
    deadline_us: u64,
    gate_point: driver::Point,
    literal_late_us: u128,
    raw: driver::Sample,
}
fn run(long: bool) {
    assert!(!cfg!(debug_assertions));
    assert!(std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none());
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measurement.0);
    let mut f = ObservationPipeline::top_position_async_body_witness_fixture();
    let mut witness = driver::State::new(f.settings.clone());
    let mut previous = None;
    let mut first_fault = None;
    let mut worst_gate = None;
    let started = Instant::now();
    let (ticks, cadence_us, seconds, peer_every) = if long {
        (600, 100_000, 60, 10)
    } else {
        (60, 50_000, 3, 20)
    };
    let (mut count, mut peers, mut missed, mut max_late) = (0, 0, 0, 0);
    for tick in 0..ticks {
        let deadline_us = tick * cadence_us;
        let deadline = started + Duration::from_micros(deadline_us);
        let before_sleep = point(&started);
        let wait = deadline.checked_duration_since(Instant::now());
        let slept = wait.is_some();
        if let Some(wait) = wait {
            std::thread::sleep(wait);
        }
        let after_sleep = point(&started);
        let gate_at = Instant::now();
        let late = gate_at.saturating_duration_since(deadline).as_micros();
        let gate_point = driver::Point {
            wall_us: u64::try_from(
                gate_at
                    .checked_duration_since(started)
                    .expect("gate clock before origin")
                    .as_micros(),
            )
            .expect("gate clock overflow"),
            cpu_us: actual_owner::cpu_now(),
        };
        max_late = max_late.max(late);
        missed += u64::from(late >= u128::from(cadence_us));
        let deferrals_before = f.emission_telemetry().0;
        let emitted = 1 + u64::from(long && (300..350).contains(&tick));
        let emit_begin = point(&started);
        for _ in 0..emitted {
            f.emit(if count % 2 == 0 { 4.0 } else { 5.0 });
            count += 1;
        }
        let emit_end = point(&started);
        let deferrals = f
            .emission_telemetry()
            .0
            .checked_sub(deferrals_before)
            .expect("fixture deferral counter moved backwards");
        let peer_begin = point(&started);
        if tick % peer_every == peer_every - 1 {
            f.peer();
            peers += 1;
        }
        let peer_end = point(&started);
        let sample = driver::Sample {
            tick,
            deadline_us,
            previous,
            before_sleep,
            after_sleep,
            emit_begin,
            emit_end,
            peer_begin,
            peer_end,
            slept,
            emitted,
            deferrals,
        };
        // Attach the whole same-tick sample to the ORIGINAL literal gate maximum.
        if late == max_late {
            worst_gate = Some(GateRecord {
                tick,
                deadline_us,
                gate_point,
                literal_late_us: late,
                raw: sample,
            });
        }
        if let Err(fault) = witness.record(&f.settings, sample) {
            first_fault.get_or_insert((fault, sample));
        }
        // Independently observed endpoints; never obtain this link from the reducer.
        previous = Some(driver::Previous {
            tick,
            begin: after_sleep,
            end: peer_end,
        });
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
    let view = body::snapshot().expect("configured actual body recorder");
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    drop(measurement);
    println!(
        "F3_DRIVER_PROFILE=long={long};real_elapsed_us={};stress={count};seeds=2;peers={peers};ticks={ticks};peer_every={peer_every};cadence_us={cadence_us};missed_periods={missed};max_late_us={max_late};per_tick_drain=false;drop_wall_us={drop_us};receipt_wait_us={receipt_us};qualification=false;driver_cpu_thread=driver;cpu_sampling=adjacent_paired_points;probe_overhead_included=true;cross_origin_body_comparison=false;peer_section_without_due_call_is_probe_overhead=true",
        started.elapsed().as_micros()
    );
    println!(
        "F3_DRIVER_SUMMARY={:?};first_fault={first_fault:?};sticky_fault={:?}",
        witness.summary, witness.fault
    );
    println!("F3_DRIVER_GATE={worst_gate:?}");
    for (rank, row) in witness.summary.worst.iter().enumerate() {
        println!("F3_DRIVER_SAMPLE=rank={rank};record={row:?}");
    }
    for index in [
        usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1),
        0,
    ] {
        let family = &snapshot.families[index];
        println!(
            "F3_DRIVER_FAMILY=family={:?};observed={};lost={};queue_max_us={};item_body_max_us={}",
            family.family,
            family.observed,
            family.lost,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    super::body_diagnostic::report(&f.settings, &view, facts, peers);
    let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
    let driver_charge =
        std::mem::size_of::<driver::State>() + std::mem::size_of::<Option<GateRecord>>();
    let diagnostic_charge = driver_charge + body::STORAGE_BYTES + actual_owner::STORAGE_BYTES;
    println!(
        "F3_DRIVER_MEMORY=requested_live={live};requested_high={high};native_fixed_and_stacks={};diagnostic_charge={diagnostic_charge};driver_charge={driver_charge};process_rss=false;auxiliary_native_stacks_excluded=true",
        fixed + stacks
    );
    assert!(live + fixed + stacks + diagnostic_charge < 64 * 1024 * 1024);
    assert!(high + fixed + stacks + diagnostic_charge < 96 * 1024 * 1024);
    let gate = worst_gate.expect("every executed profile has a literal gate sample");
    assert_eq!(
        (gate.tick, gate.deadline_us),
        (gate.raw.tick, gate.raw.deadline_us)
    );
    assert_eq!(gate.literal_late_us, max_late);
    assert_eq!(
        u128::from(
            gate.gate_point
                .wall_us
                .checked_sub(gate.deadline_us)
                .expect("gate before deadline")
        ),
        gate.literal_late_us
    );
    assert!(gate.gate_point.cpu_us.is_some());
    assert!(Arc::ptr_eq(&witness.settings, &f.settings));
    assert!(witness.fault.is_none() && first_fault.is_none());
    assert!(!witness.summary.missing_cpu);
    assert_eq!(
        (witness.summary.records, witness.summary.emitted),
        (ticks, count)
    );
    assert_eq!(witness.summary.first.unwrap().raw.tick, 0);
    assert_eq!(witness.summary.last.unwrap().raw.tick, ticks - 1);
    assert_eq!((count, peers), if long { (650, 60) } else { (60, 3) });
    assert_eq!(
        missed, 0,
        "scheduled periods missed; no catch-up qualification"
    );
    f.verify(&snapshot, facts, peers);
}
#[test]
#[ignore = "new driver phase witness; first short requires exact independent admission"]
fn short_driver_intervals_keep_tick_previous_work_and_actual_source_completion() {
    run(false);
}
#[test]
#[ignore = "driver and body original-profile diagnosis only; never async qualification"]
fn original_profile_driver_intervals_identify_missed_deadline_without_qualifying_async() {
    run(true);
}
