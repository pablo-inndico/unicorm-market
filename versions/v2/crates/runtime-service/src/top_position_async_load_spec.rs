//! Actual source lane and asynchronous owner under a paced sampled-family load.
use super::*;
struct Measurement(bool);
impl Drop for Measurement {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.0, Ordering::Release);
    }
}
#[test]
#[ignore = "native exact fixture characterization before real60s release load"]
fn enabled_f3_async_source_and_trade_peer_publish_and_close_actual_receipts() {
    let mut f = ObservationPipeline::top_position_async_fixture();
    for _ in 0..9 {
        f.emit(5.0);
    }
    f.peer();
    let snapshot = f.drain(11, 1);
    f.verify(&snapshot, 11, 1);
    f.finish();
}
#[test]
#[ignore = "release-only60 real seconds; exact isolated process with actual completion"]
fn enabled_f3_async_60_seconds_and_burst_preserve_original_budgets() {
    assert!(!cfg!(debug_assertions));
    assert!(std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none());
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measurement.0);
    let mut f = ObservationPipeline::top_position_async_fixture();
    let started = Instant::now();
    let (mut count, mut peers, mut missed, mut maximum_late) = (0, 0, 0, 0);
    for tick in 0..600_u64 {
        let deadline = started + Duration::from_micros(tick * 100_000);
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        let late = Instant::now()
            .saturating_duration_since(deadline)
            .as_micros();
        maximum_late = maximum_late.max(late);
        missed += u64::from(late >= 100_000);
        for _ in 0..(1 + usize::from((300..350).contains(&tick))) {
            f.emit(4.0 + f64::from(count % 2));
            count += 1;
        }
        if tick % 10 == 9 {
            f.peer();
            peers += 1;
        }
    }
    if let Some(wait) = (started + Duration::from_secs(60)).checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
    assert!(started.elapsed() >= Duration::from_secs(60));
    assert_eq!((count, peers), (650, 60));
    assert_eq!(
        missed, 0,
        "producer missed a100ms schedule period; catch-up is not prescribed load"
    );
    let s = f.drain(652, 60);
    for index in [
        usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1),
        0,
    ] {
        let family = &s.families[index];
        println!(
            "F3_ASYNC_DIAGNOSTIC=family={:?};observed={};lost={};queue_max_us={};item_body_max_us={}",
            family.family,
            family.observed,
            family.lost,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    f.verify(&s, 652, 60);
    let family = &s.families[usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1)];
    let (deferrals, emission_wait_max_us) = f.emission_telemetry();
    println!(
        "F3_ASYNC_ADMISSION=producer_deferrals={deferrals};emission_wait_max_us={emission_wait_max_us};intended_stress_admissions=650;double_binding=false"
    );
    println!(
        "F3_ASYNC=real_elapsed_us={};scheduled_ticks=600;facts=652;stress_facts=650;peers=60;burst_s=5;missed_periods={missed};max_late_us={maximum_late};queue_max_us={};queue_p99_upper_bound_us={};queue_percentiles_sampled=false;item_body_max_us={};processing_percentiles_sampled=false;queue_high_water={};recording=false;real_receive_clocks=true",
        started.elapsed().as_micros(),
        family.telemetry.queue_age_max_us,
        family.telemetry.queue_age_max_us,
        family.telemetry.processing_latency_max_us,
        family.telemetry.queue_high_water
    );
    let live = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    let (drop_us, receipt_us) = f.finish();
    drop(f);
    drop(s);
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
    drop(measurement);
    println!(
        "F3_ASYNC_MEMORY=requested_live_bytes={live};requested_high_water_bytes={high};native_custody_charge_bytes={};combined_live_bytes={};combined_high_water_bytes={};auxiliary_native_stacks_excluded=true;process_rss=false;drop_wall_us={drop_us};receipt_wait_us={receipt_us}",
        fixed + stacks,
        live + fixed + stacks,
        high + fixed + stacks
    );
    assert!(live + fixed + stacks < 64 * 1024 * 1024);
    assert!(high + fixed + stacks < 96 * 1024 * 1024);
}

#[path = "observation_pipeline/top_position_source/async_diagnostic_spec.rs"]
mod diagnostic;

#[path = "observation_pipeline/top_position_source/body_diagnostic_spec.rs"]
mod body_diagnostic;

#[path = "observation_pipeline/top_position_source/driver_diagnostic_spec.rs"]
mod driver_diagnostic;

#[path = "observation_pipeline/top_position_source/queue_diagnostic_spec.rs"]
mod queue_diagnostic;

#[path = "observation_pipeline/top_position_source/queue_campaign_spec.rs"]
mod queue_campaign;

#[path = "observation_pipeline/top_position_source/queue_wall_spec.rs"]
mod queue_wall;
