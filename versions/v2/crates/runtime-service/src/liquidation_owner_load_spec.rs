//! Rich component service measurements, separate from concurrent NORMAL/public port.
use super::*;
use v2_market_data_binance::liquidation::LiquidationCompanionDisposition;
use v2_market_observation::liquidation::MAX_LIQUIDATION_SAMPLES;
struct Measurement(bool);
impl Drop for Measurement {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.0, Ordering::Release);
    }
}
struct Samples {
    cpu: Vec<u32>,
    wall: Vec<u32>,
    processing: Vec<u32>,
    queue: Vec<u32>,
}
impl Samples {
    fn new(count: usize) -> Self {
        Self {
            cpu: Vec::with_capacity(count),
            wall: Vec::with_capacity(count),
            processing: Vec::with_capacity(count),
            queue: Vec::with_capacity(count),
        }
    }
    fn report(&mut self, profile: &str) {
        latency(profile, "inner_handoff_cpu", &mut self.cpu, (50, 50, 250));
        latency(
            profile,
            "inner_handoff_wall",
            &mut self.wall,
            (u32::MAX, 50, u32::MAX),
        );
        latency(
            profile,
            "owner_to_paired_publication",
            &mut self.processing,
            (1_000, 2_000, 5_000),
        );
        latency(
            profile,
            "sequential_queue_age",
            &mut self.queue,
            (u32::MAX, 50_000, 250_000),
        );
    }
}
fn latency(profile: &str, population: &str, values: &mut [u32], limits: (u32, u32, u32)) {
    assert!(
        !values.is_empty(),
        "missing {profile}/{population} population"
    );
    values.sort_unstable();
    let (p95, p99, max) = (
        percentile(values, 95),
        percentile(values, 99),
        *values.last().unwrap(),
    );
    println!(
        "LIQUIDATION_COMPONENT_LATENCY=profile={profile};population={population};count={};p95_us={p95};p99_us={p99};max_us={max}",
        values.len()
    );
    assert!(
        p95 < limits.0 && p99 < limits.1 && max < limits.2,
        "{profile}/{population} exceeded original ceilings: p95={p95} p99={p99} max={max}"
    );
}
fn profile(name: &str, count: usize, baseline: usize) {
    let mut samples = Samples::new(count);
    let mut fixture = ObservationPipeline::liquidation_load_fixture();
    let mut first_two = [0; 2];
    let mut populated_live = 0;
    let started = Instant::now();
    for index in 0..count {
        let input = fixture.accepted_for_load(if index % 2 == 0 {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        });
        let Some(LiquidationCompanionDisposition::Available(value)) = input.liquidation else {
            panic!("rich input required")
        };
        if index < 2 {
            first_two[index] = value.receive_time_us;
        }
        let wall_started = Instant::now();
        let cpu_started = handoff_cpu_started();
        let (admission, allocations) =
            count_local_handoff_allocations(|| fixture.handoff_for_load(&input));
        samples
            .cpu
            .push(narrow_latency(u128::from(handoff_cpu_elapsed_us(
                cpu_started,
            ))));
        samples
            .wall
            .push(narrow_latency(wall_started.elapsed().as_micros()));
        assert_eq!(admission, IngressOutcome::Accepted);
        assert_eq!(allocations, 0, "{name} inner handoff allocations");
        let process_started = Instant::now();
        let snapshot = fixture.process_for_load();
        samples
            .processing
            .push(narrow_latency(process_started.elapsed().as_micros()));
        samples
            .queue
            .push(u32::try_from(snapshot.families[3].telemetry.queue_age_us).unwrap());
        let first = first_two[usize::from(index >= MAX_LIQUIDATION_SAMPLES)];
        fixture.verify_for_load(&snapshot, value, index + 1, first);
        if index + 1 == count || index + 1 == MAX_LIQUIDATION_SAMPLES {
            populated_live = populated_live.max(
                ALLOCATOR_LIVE_BYTES
                    .load(Ordering::Acquire)
                    .saturating_sub(baseline),
            );
        }
    }
    let service_s = started.elapsed().as_secs_f64();
    let service_rate = count as f64 / service_s;
    println!(
        "LIQUIDATION_COMPONENT_SERVICE=profile={name};count={count};elapsed_s={service_s};unpaced_per_second={service_rate};concurrent_offered_load=false;canonical_and_oracles_included=true"
    );
    if count == 13_000 {
        assert!(service_rate >= 500.0, "125% of400/s burst margin missing");
    }
    if count == MAX_LIQUIDATION_SAMPLES + 1 {
        let expiry_started = Instant::now();
        let expired = fixture.expire_for_load();
        let timer = narrow_latency(expiry_started.elapsed().as_micros());
        let view = expired.liquidation.unwrap().window;
        assert_eq!(expired.families[3].observed, count as u64);
        assert_eq!(view.retained_samples, 0);
        assert!(
            view.sides.iter().all(|side| side.samples == 0
                && side.notional.is_none()
                && side.intensity.is_none())
        );
        println!(
            "LIQUIDATION_COMPONENT_TIMER=profile={name};population=single_controlled_expiry;count=1;elapsed_us={timer};max_us={timer};tail_distribution_proven=false"
        );
        assert!(
            timer < 5_000,
            "controlled expiry exceeded original5ms maximum: {timer}"
        );
    }
    println!(
        "LIQUIDATION_COMPONENT_MEMORY=profile={name};populated_rust_live_delta_bytes={populated_live};buffers_and_cold_setup_included=true;native_stacks_measured=false;process_rss=false"
    );
    assert!(
        populated_live < 64 * 1024 * 1024,
        "{name} original64MiB live ceiling"
    );
    fixture.finish_load();
    drop(fixture);
    samples.report(name);
}
#[test]
#[ignore = "release-only genuine allocator and actual rich owner/cache; owned exact child"]
fn actual_rich_liquidation_owner_and_maximum_retention_respect_original_budgets() {
    diagnostic_unit_child(
        "observation_pipeline_spec::liquidation_owner_load_spec::actual_rich_liquidation_owner_and_maximum_retention_respect_original_budgets",
        || {
            assert!(!cfg!(debug_assertions), "release artifact required");
            assert!(
                std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none(),
                "diagnostic mode is not NORMAL acceptance"
            );
            let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
            LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
            let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
            assert!(!measurement.0, "nested measurement is unsupported");
            profile("13k_unpaced_service", 13_000, baseline);
            profile(
                "maximum_retained_plus_one",
                MAX_LIQUIDATION_SAMPLES + 1,
                baseline,
            );
            let high = LOAD_HIGH_WATER_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            drop(measurement);
            println!(
                "LIQUIDATION_COMPONENT_HIGH_WATER=rust_requested_delta_bytes={high};setup_and_buffers_included=true;process_rss=false;native_stacks_measured=false;complete_NORMAL_gate_still_required=true"
            );
            assert!(
                high < 96 * 1024 * 1024,
                "original96MiB requested high-water ceiling"
            );
        },
    );
}
