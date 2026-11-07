//! Actual public handoff and asynchronous owner; not a live-provider experiment.
use super::*;
use crate::observation_pipeline::liquidation::port_validation::Fixture;
use v2_market_observation::{ObservationSnapshot, liquidation::LiquidationOrderSide as Side};

struct Measurement(bool);
impl Drop for Measurement {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.0, Ordering::Release);
    }
}
fn verify(s: &ObservationSnapshot, expected: TypedObservation, first: u64, count: u64, peers: u64) {
    let liq = s.liquidation.unwrap();
    let last = liq.latest.unwrap();
    let ObservationPayload::ForcedLiquidationDetails(details) = expected.payload else {
        unreachable!()
    };
    assert_eq!(last.details, details);
    assert_eq!(last.sample, expected.header.sample);
    assert_eq!(last.limitations, expected.header.limitations);
    assert_eq!(
        (s.settings_revision, s.settings_fingerprint),
        (
            last.sample.source.settings_revision,
            last.sample.source.settings_fingerprint
        )
    );
    assert_eq!(
        (liq.settings_revision, liq.settings_fingerprint),
        (s.settings_revision, s.settings_fingerprint)
    );
    let v = liq.window;
    assert_eq!(
        (liq.owner_generation, v.source),
        (3, Some(last.sample.source))
    );
    assert_eq!(v.first_receive_time_us, Some(first));
    assert_eq!(v.last_receive_time_us, Some(last.sample.receive_time_us));
    assert_eq!(
        v.last_input_receive_time_us,
        Some(last.sample.receive_time_us)
    );
    assert_eq!(v.covered_span_us, last.sample.receive_time_us - first);
    assert_eq!(v.retained_samples as u64, count);
    assert_eq!([v.sides[0].side, v.sides[1].side], [Side::Buy, Side::Sell]);
    assert_eq!(v.availability, ObservationAvailability::Partial);
    assert_eq!(v.limitations, expected.header.limitations);
    for (index, side) in v.sides.iter().enumerate() {
        let n = if index == 0 {
            count.div_ceil(2)
        } else {
            count / 2
        };
        assert_eq!(side.samples as u64, n);
        let amount = (n > 0).then_some(n as f64 * 98.5);
        assert_eq!(side.notional, amount);
        assert_eq!(
            side.intensity,
            amount
                .and_then(|a| v2_runtime_core::quote_amount_per_second(a, v.covered_span_us).ok())
        );
    }
    for (index, n, generation) in [(3, count, 3), (0, peers, 1)] {
        let f = &s.families[index];
        assert_eq!((f.observed, f.lost, f.generation), (n, 0, generation));
        assert_eq!(f.telemetry.queue_depth, 0);
        assert!(f.telemetry.queue_high_water <= f.telemetry.queue_capacity);
        assert_eq!(f.telemetry.fair_service_turns, n);
        assert!(f.telemetry.queue_age_max_us < 250_000);
        assert!(f.telemetry.processing_latency_max_us < 5_000);
    }
    assert_eq!(s.families[3].telemetry.queue_capacity, 128);
    assert_eq!(s.families[3].last_sequence, 0);
    assert_eq!(
        &*s.families[0].limitations,
        &[LimitationCode::PayloadIdentityMissing]
    );
}
fn latency(population: &str, values: &mut [u32], cpu: bool) {
    assert_eq!(values.len(), 13_000);
    values.sort_unstable();
    let (p95, p99, max) = (
        percentile(values, 95),
        percentile(values, 99),
        *values.last().unwrap(),
    );
    println!(
        "LIQUIDATION_PUBLIC_HANDOFF=population={population};count={};p95_us={p95};p99_us={p99};max_us={max}",
        values.len()
    );
    assert!(p99 < 50, "{population} original50us p99 ceiling");
    if cpu {
        assert!(max < 250, "original250us CPU maximum");
    }
}

#[test]
fn ordinary_public_liquidation_and_trade_use_async_cache_and_actual_native_completion() {
    let mut f = Fixture::new();
    let receipt = f.cleanup_receipt();
    let mut expected = None;
    let mut first = 0;
    for index in 0..9 {
        let input = f.prepare(if index % 2 == 0 {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        });
        let fact = f.expected(&input);
        if index == 0 {
            first = fact.header.sample.receive_time_us;
        }
        assert_eq!(f.send(&input), IngressOutcome::Accepted);
        expected = Some(fact);
    }
    f.peer();
    let snapshot = f.drain(9, 1);
    verify(&snapshot, expected.unwrap(), first, 9, 1);
    f.finish();
    assert!(receipt.load(Ordering::Acquire));
}

#[test]
fn public_fixture_unwind_requires_intended_panic_and_successful_native_cleanup() {
    let mut f = Fixture::new();
    let receipt = f.cleanup_receipt();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let input = f.prepare(AggressorSide::Buy);
        assert_eq!(f.send(&input), IngressOutcome::Accepted);
        f.drain(1, 0);
        panic!("controlled public liquidation fixture assertion unwind");
    }));
    let error = outcome.expect_err("controlled assertion must unwind");
    assert_eq!(
        error.downcast_ref::<&str>(),
        Some(&"controlled public liquidation fixture assertion unwind")
    );
    assert!(
        receipt.load(Ordering::Acquire),
        "actual native completion must precede success"
    );
}

#[test]
#[ignore = "release-only60 real seconds through public port and async owner; owned child"]
fn public_liquidation_port_and_async_owner_respect_original_budgets() {
    diagnostic_unit_child(
        "observation_pipeline_spec::liquidation_public_load_spec::public_liquidation_port_and_async_owner_respect_original_budgets",
        || {
            assert!(!cfg!(debug_assertions));
            assert!(std::env::var_os("V2_LOAD_PROCESSING_DIAGNOSTICS").is_none());
            let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
            LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
            let measurement = Measurement(MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel));
            assert!(!measurement.0);
            let mut cpu = Vec::with_capacity(13_000);
            let mut wall = Vec::with_capacity(13_000);
            let mut f = Fixture::new();
            let mut first = 0;
            let mut last = None;
            let mut count = 0_u64;
            let (mut late_ticks, mut missed_periods, mut catch_up_ticks, mut max_late_us) =
                (0_u64, 0_u64, 0_u64, 0_u64);
            let started = Instant::now();
            for tick in 0..12_000_u64 {
                let deadline = started + Duration::from_micros(tick * 5_000);
                if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                } else if tick != 0 {
                    catch_up_ticks += 1;
                }
                let late = u64::try_from(
                    Instant::now()
                        .saturating_duration_since(deadline)
                        .as_micros(),
                )
                .unwrap();
                late_ticks += u64::from(late > 0);
                missed_periods += u64::from(late >= 5_000);
                max_late_us = max_late_us.max(late);
                for _ in 0..(1 + usize::from((6000..7000).contains(&tick))) {
                    let input = f.prepare(if count % 2 == 0 {
                        AggressorSide::Buy
                    } else {
                        AggressorSide::Sell
                    });
                    let fact = f.expected(&input);
                    if count == 0 {
                        first = fact.header.sample.receive_time_us;
                    }
                    let wall_start = Instant::now();
                    let cpu_start = handoff_cpu_started();
                    let (outcome, allocations) = count_local_handoff_allocations(|| f.send(&input));
                    cpu.push(narrow_latency(u128::from(handoff_cpu_elapsed_us(
                        cpu_start,
                    ))));
                    wall.push(narrow_latency(wall_start.elapsed().as_micros()));
                    assert_eq!(outcome, IngressOutcome::Accepted);
                    assert_eq!(allocations, 0);
                    count += 1;
                    last = Some(fact);
                }
                if tick % 200 == 199 {
                    f.peer();
                }
            }
            if let Some(wait) =
                (started + Duration::from_secs(60)).checked_duration_since(Instant::now())
            {
                std::thread::sleep(wait);
            }
            assert!(started.elapsed() >= Duration::from_secs(60));
            println!(
                "LIQUIDATION_PUBLIC_SCHEDULE=real_elapsed_us={};planned_ticks=12000;late_ticks={late_ticks};overdue_by_period={missed_periods};catch_up_ticks={catch_up_ticks};max_late_us={max_late_us};intended_liquidations=13000;intended_peers=60;real_receive_clocks=true",
                started.elapsed().as_micros()
            );
            assert_eq!(count, 13_000);
            let snapshot = f.drain(13_000, 60);
            verify(&snapshot, last.unwrap(), first, 13_000, 60);
            let qmax = snapshot.families[3].telemetry.queue_age_max_us;
            let pmax = snapshot.families[3].telemetry.processing_latency_max_us;
            let queue_p99_bound = (qmax < 50_000).then_some(qmax);
            println!(
                "LIQUIDATION_PUBLIC_ASYNC=raw=13000;peers=60;queue_age_max_us={qmax};queue_p99_upper_bound_us={queue_p99_bound:?};queue_percentile_sampled=false;item_body_max_us={pmax};processing_percentiles_sampled=false;coalesced_publication=true;handoff_allocations=0"
            );
            let live = ALLOCATOR_LIVE_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            let (drop_us, receipt_us) = f.finish();
            drop(f);
            latency("cpu", &mut cpu, true);
            latency("wall", &mut wall, false);
            let high = LOAD_HIGH_WATER_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            let (fixed, stacks) = ObservationPipeline::native_custody_memory_charge_for_test();
            drop(measurement);
            println!(
                "LIQUIDATION_PUBLIC_MEMORY=populated_rust_live_bytes={live};rust_high_water_bytes={high};original_custody_charge_bytes={};combined_live_bytes={};combined_high_bytes={};auxiliary_native_stacks_excluded=true;root_metadata_may_overlap_cold_rust=true;process_rss=false;pipeline_drop_wall_us={drop_us};owner_receipt_wait_us={receipt_us}",
                fixed + stacks,
                live + fixed + stacks,
                high + fixed + stacks
            );
            assert!(live + fixed + stacks < 64 * 1024 * 1024);
            assert!(high + fixed + stacks < 96 * 1024 * 1024);
        },
    );
}
