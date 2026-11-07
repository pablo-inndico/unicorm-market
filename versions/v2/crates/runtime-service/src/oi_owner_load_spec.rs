//! Actual OI component measurements; separate from the concurrent NORMAL gate.
use super::*;
use crate::observation_pipeline::OpenInterestFixture;

struct Measurement {
    previous: bool,
}
impl Drop for Measurement {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.previous, Ordering::Release);
    }
}
fn latency(name: &str, values: &mut [u32]) {
    values.sort_unstable();
    let p95 = percentile(values, 95);
    let p99 = percentile(values, 99);
    let max = *values.last().unwrap();
    println!(
        "OI_COMPONENT_LATENCY=population={name};count={};p95_us={p95};p99_us={p99};max_us={max};end=paired_cache_publication",
        values.len()
    );
    assert!(p95 < 1_000, "{name} p95 {p95}");
    assert!(p99 < 2_000, "{name} p99 {p99}");
    assert!(max < 5_000, "{name} max {max}");
}
fn elapsed(start: Instant) -> u32 {
    u32::try_from(start.elapsed().as_micros()).expect("measurement duration overflow")
}

#[test]
#[cfg(unix)]
#[ignore = "isolated release-only actual OI reducer/publication/recorder budget proof"]
fn actual_oi_owner_publication_and_recorder_respect_slice_budgets() {
    diagnostic_unit_child(
        "observation_pipeline_spec::oi_owner_load_spec::actual_oi_owner_publication_and_recorder_respect_slice_budgets",
        || {
            assert!(!cfg!(debug_assertions), "release artifact required");
            let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
            LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
            let measurement = Measurement {
                previous: MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel),
            };
            let mut current_us = Vec::with_capacity(6000);
            let mut history_us = Vec::with_capacity(30);
            let mut pressure_us = Vec::with_capacity(33);
            let mut fixture = OpenInterestFixture::new(true);
            fixture.install_recorder("oi-normal", false);
            let mut previous: Option<v2_market_observation::CurrentOpenInterestView> = None;
            let started = Instant::now();
            for tick in 0_u32..6000 {
                if tick % 100 == 0 {
                    fixture.mark(100.0);
                }
                let before = Instant::now();
                let value = 100.0 + f64::from(tick % 100);
                let snapshot = fixture.current(value);
                current_us.push(elapsed(before));
                let current = snapshot.current.unwrap();
                assert_eq!(current.open_interest_base, value);
                assert_eq!(
                    current.identity.provider_sequence,
                    u64::from(tick + tick / 100 + 2)
                );
                assert_eq!(
                    current.identity.source.route,
                    SourceRoute::CurrentOpenInterest
                );
                assert_eq!(current.identity.source.source_generation, 1);
                assert_eq!(
                    current.identity.source.settings_revision,
                    fixture.settings.revision()
                );
                assert_eq!(
                    current.identity.source.settings_fingerprint,
                    fixture.settings.fingerprint()
                );
                if let Some(previous) = previous {
                    let inputs = snapshot.relative_inputs.unwrap();
                    assert_eq!(inputs.current, current.identity);
                    assert_eq!(inputs.previous, Some(previous.identity));
                    assert_eq!(inputs.mark, None);
                    assert_eq!(
                        snapshot.relative_change.value,
                        Some((value - previous.open_interest_base) / previous.open_interest_base)
                    );
                    assert_eq!(
                        current.observed_cadence_us,
                        Some(current.identity.receive_time_us - previous.identity.receive_time_us)
                    );
                } else {
                    assert_eq!(snapshot.relative_inputs, None);
                    assert_eq!(snapshot.relative_change.value, None);
                    assert_eq!(current.observed_cadence_us, None);
                }
                let marked = snapshot.marked_inputs.unwrap();
                assert_eq!(marked.current, current.identity);
                assert_eq!(marked.previous, None);
                let mark = marked.mark.unwrap();
                assert_eq!(mark.provider_sequence, u64::from(101 * (tick / 100) + 1));
                assert_eq!(mark.source.route, SourceRoute::MarkPrice);
                assert_eq!(mark.source.settings_revision, fixture.settings.revision());
                assert_eq!(
                    mark.source.settings_fingerprint,
                    fixture.settings.fingerprint()
                );
                assert!(mark.receive_time_us <= current.identity.receive_time_us);
                assert_eq!(snapshot.marked_quote_amount.value, Some(value * 100.0));
                previous = Some(current);
                if tick % 200 == 0 {
                    let index = u64::from(tick / 200);
                    let before = Instant::now();
                    let historical = fixture.history(index);
                    history_us.push(elapsed(before));
                    assert_eq!(historical.current, snapshot.current);
                    assert_eq!(historical.marked_inputs, snapshot.marked_inputs);
                }
                let scheduled = started + Duration::from_micros(u64::from(tick + 1) * 100);
                while Instant::now() < scheduled {
                    std::hint::spin_loop();
                }
            }
            let refusals = fixture.ordinary_refusals;
            assert_eq!(
                fixture
                    .recorder()
                    .status(ObservationFamily::CurrentOpenInterest)
                    .drops,
                refusals
            );

            let deadline = Instant::now() + Duration::from_secs(5);
            while fixture
                .recorder()
                .status(ObservationFamily::HistoricalOpenInterest)
                .market_records
                != 30
            {
                assert!(
                    Instant::now() < deadline,
                    "normal historical rows failed to persist"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            let normal_live = ALLOCATOR_LIVE_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            fixture.close().unwrap();
            let counts = fixture.terminal_counts.unwrap();
            assert_eq!(counts[0] + refusals, 6000);
            assert_eq!(counts[1], 30);
            assert_eq!(counts[2], refusals);
            assert_eq!(counts[3], 0);
            drop(fixture);
            let mut pressure = OpenInterestFixture::new(true);
            pressure.install_recorder("oi-pressure", true);
            for index in 0..33 {
                let before = Instant::now();
                let snapshot = pressure.history(index);
                pressure_us.push(elapsed(before));
                assert_eq!(snapshot.history.received_rows, index + 1);
            }
            assert_eq!(
                pressure
                    .recorder()
                    .status(ObservationFamily::HistoricalOpenInterest)
                    .depth,
                32
            );
            assert_eq!(
                pressure
                    .recorder()
                    .status(ObservationFamily::HistoricalOpenInterest)
                    .drops,
                1
            );
            pressure.current(100.0);
            let peer = pressure.current(110.0);
            assert_eq!(peer.relative_change.value, Some(0.1));
            assert_eq!(pressure.ordinary_refusals, 0);

            let pressure_live = ALLOCATOR_LIVE_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            pressure.close().unwrap();
            assert_eq!(pressure.terminal_counts, Some([2, 32, 0, 1]));
            drop(pressure);
            let high = LOAD_HIGH_WATER_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(baseline);
            drop(measurement);
            println!(
                "OI_COMPONENT_MEMORY=normal_live_bytes={normal_live};pressure_live_bytes={pressure_live};high_water_bytes={high};setup_and_buffers_included=true;allocator=Rust_requested_bytes;native_stacks_measured=false;process_rss=false;current_count=6000;reference_count=60;history_count=30;pressure_history=33;pressure_refusals=1;ordinary_recorder_refusals={refusals};publication_refusals=0"
            );
            latency("current", &mut current_us);
            latency("history", &mut history_us);
            latency("pressure_history", &mut pressure_us);
            assert!(
                normal_live < 4 * 1024 * 1024,
                "normal SliceD Rust live growth {normal_live}"
            );
            assert!(
                pressure_live <= high,
                "pressure measurement exceeded observed highwater"
            );
            assert!(high < 8 * 1024 * 1024, "SliceD Rust highwater {high}");
        },
    );
}
