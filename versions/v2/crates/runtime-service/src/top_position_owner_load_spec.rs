//! Sequential real F3 owner measurements; asynchronous throughput is a separate gate.
use super::*;
struct Measurement(bool);
impl Drop for Measurement {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.0, Ordering::Release);
    }
}
fn latency(name: &str, values: &mut [u32], ceilings: (u32, u32, u32)) {
    assert_eq!(values.len(), 650);
    values.sort_unstable();
    let (p95, p99, max) = (
        percentile(values, 95),
        percentile(values, 99),
        *values.last().unwrap(),
    );
    println!(
        "F3_COMPONENT_LATENCY=population={name};count=650;p95_us={p95};p99_us={p99};max_us={max}"
    );
    assert!(
        p95 < ceilings.0 && p99 < ceilings.1 && max < ceilings.2,
        "{name} exceeded original ceilings: p95={p95} p99={p99} max={max}"
    );
}
#[test]
#[ignore = "release-only exact isolated process with real allocator and native fixture"]
fn enabled_f3_actual_owner_service_and_paired_publication_respect_original_budgets() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    assert!(std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none());
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
    let measure = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
    assert!(!measure.0, "nested global allocator measurement");
    let mut cpu = Vec::with_capacity(650);
    let mut wall = Vec::with_capacity(650);
    let mut processing = Vec::with_capacity(650);
    let mut queue = Vec::with_capacity(650);
    let mut fixture = ObservationPipeline::top_position_owner_load_fixture();
    let started = Instant::now();
    let mut live = 0;
    for index in 0..650 {
        let ratio = 4.0 + f64::from(index % 2);
        let item = fixture.prepare(ratio);
        let original = item;
        let wall_started = Instant::now();
        let cpu_started = handoff_cpu_started();
        let (admission, allocations) = count_local_handoff_allocations(|| fixture.admit(item));
        cpu.push(narrow_latency(u128::from(handoff_cpu_elapsed_us(
            cpu_started,
        ))));
        wall.push(narrow_latency(wall_started.elapsed().as_micros()));
        admission.unwrap();
        assert_eq!(
            allocations, 0,
            "F3 direct mapper plus preserving ingress allocated"
        );
        let process_started = Instant::now();
        let snapshot = fixture.process();
        processing.push(narrow_latency(process_started.elapsed().as_micros()));
        let family =
            &snapshot.families[usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1)];
        queue.push(u32::try_from(family.telemetry.queue_age_us).unwrap());
        fixture.verify(&snapshot, index as u64 + 3, ratio);
        assert_eq!(
            snapshot
                .top_position
                .as_ref()
                .unwrap()
                .raw
                .latest
                .unwrap()
                .header,
            original.header
        );
        live = live.max(
            ALLOCATOR_LIVE_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline),
        );
    }
    let elapsed = started.elapsed().as_secs_f64();
    let rate = 650.0 / elapsed;
    assert!(
        rate >= 25.0,
        "125% of30/s burst service margin absent: {rate}"
    );
    assert!(
        live < 64 * 1024 * 1024,
        "original64MiB requested live ceiling"
    );
    fixture.close();
    drop(fixture);
    let high = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Acquire)
        .saturating_sub(baseline);
    drop(measure);
    assert!(
        high < 96 * 1024 * 1024,
        "original96MiB requested high-water ceiling"
    );
    println!(
        "F3_COMPONENT_SERVICE=count=650;elapsed_s={elapsed};unpaced_per_second={rate};concurrent_throughput_proven=false;oracles_included=true;recording=false"
    );
    println!(
        "F3_COMPONENT_MEMORY=requested_live_delta_bytes={live};requested_high_water_delta_bytes={high};setup_and_buffers_included=true;process_rss=false;native_stacks_measured=false"
    );
    latency(
        "direct_mapper_and_preserving_ingress_cpu",
        &mut cpu,
        (50, 50, 250),
    );
    latency(
        "direct_mapper_and_preserving_ingress_wall",
        &mut wall,
        (u32::MAX, 50, u32::MAX),
    );
    latency(
        "owner_to_paired_publication",
        &mut processing,
        (1_000, 2_000, 5_000),
    );
    latency(
        "sequential_queue_age",
        &mut queue,
        (u32::MAX, 50_000, 250_000),
    );
}
