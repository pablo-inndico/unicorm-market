//! TEST-ONLY paired actual-owner diagnostic. Never a production acceptance gate.
#[path = "service_cost_spec/fixture.rs"]
pub(super) mod fixture;
#[path = "service_cost_spec/oracle.rs"]
mod oracle;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
const BATCH: u64 = 8192;
const UNITS: u64 = BATCH * 2;
const ORDER: [bool; 8] = [true, false, false, true, false, true, true, false];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Trial {
    clock_present: bool,
    wall_us: Option<u64>,
    cpu_us: Option<u64>,
    inputs: u64,
    accepted: u64,
    units: u64,
    semantics_valid: bool,
    period_valid: bool,
    fence_delta: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Record {
    trial: Trial,
    initial_retention: usize,
    unix_begin: u64,
    unix_end: u64,
    times: Option<[u64; 6]>,
    joined: bool,
    cleanup_ok: bool,
    started: bool,
}

#[test]
#[ignore = "separately reviewed release-only diagnostic; never a load acceptance gate"]
fn paired_actual_owner_service_cost() {
    assert!(!cfg!(debug_assertions), "release diagnostic only");
    crate::observation_pipeline_spec::diagnostic_unit_child(
        "observation_pipeline::owner::run::service_cost_spec::paired_actual_owner_service_cost",
        campaign,
    );
}

fn campaign() {
    const PERIOD: u64 = 300_000_000;
    let preflight = crate::now_us();
    let period_end = (preflight / PERIOD + 1) * PERIOD;
    assert!(
        period_end - preflight >= 90_000_000,
        "incomplete: less than90s to Reference boundary; no restart"
    );
    let shared = settings();
    let mut records = [Record::default(); 16];
    assert!(
        std::mem::size_of_val(&records) + 8 * std::mem::size_of::<Result<(i128, i128), &str>>()
            <= 4096
    );
    assert!(std::mem::size_of::<[oracle::Oracle; 3]>() <= 65536);
    println!(
        "PAIRED_DIAGNOSTIC resolution_us=1 preflight={preflight} period_end={period_end} settings={:?} recorder=disabled summary_bound=4096 oracle_bound=65536 exclusions=prepared_inputs,actual_owner,Settings,native_stacks,format_buffers not_RSS=true",
        (shared.revision(), shared.fingerprint())
    );
    let mut previous = None;
    let started = run_schedule(|i, present| {
        let profile = i / 8;
        let index = i % 8;
        let seed = [0, 260096][profile];
        let initial = seed + 2048;
        let record = &mut records[i];
        record.started = true;
        record.trial.clock_present = present;
        let finished = fixture::with_owner(shared.clone(), present, |owner| {
            record.unix_begin = crate::now_us();
            for input in fixture::prepared(&shared, 1..=initial) {
                assert!(
                    fixture::apply(owner, input),
                    "seed/warmup rejected actual input"
                );
            }
            record.initial_retention = owner.rpi_trade.coverage().unwrap().retained_samples;
            let prepared = fixture::prepared(&shared, (initial + 1)..=(initial + BATCH));
            let measured = fixture::measure(owner, prepared);
            record.unix_end = crate::now_us();
            record.trial = Trial {
                clock_present: present,
                wall_us: measured.wall_us,
                cpu_us: measured.cpu_us,
                inputs: measured.inputs,
                accepted: measured.accepted,
                units: measured.units,
                fence_delta: measured.fence_delta,
                semantics_valid: measured.accepted == BATCH
                    && measured.wall_us.is_some()
                    && record.initial_retention == initial as usize,
                period_valid: false,
            };
            let state = oracle::capture(owner, initial + BATCH);
            record.times = oracle::times(&state);
            let mono_end = crate::observation_pipeline::mapper::monotonic_now_us();
            record.trial.period_valid =
                record.times.is_some_and(|t| {
                    preflight <= record.unix_begin
                        && record.unix_begin <= t[0]
                        && t[0] <= t[1]
                        && t[1] <= record.unix_end
                        && record.unix_end < period_end
                        && t[2..].iter().all(|&value| value <= mono_end)
                }) && state.reference.domain.periods.checkpoints.next_boundary_us
                    == Some(period_end)
                    && state
                        .reference
                        .domain
                        .periods
                        .checkpoints
                        .frozen
                        .iter()
                        .all(Option::is_none)
                    && state
                        .reference
                        .latest
                        .unwrap()
                        .periods
                        .checkpoints
                        .iter()
                        .all(Option::is_none);
            state
        });
        record.joined = finished.joined;
        record.cleanup_ok = finished.cleanup_ok;
        record.trial.semantics_valid &=
            finished.cleanup_ok && finished.owner_created && finished.result.is_ok();
        let cleanup_ok = finished.cleanup_ok;
        let current = finished.result.ok();
        if index % 2 == 0 {
            previous = current;
        } else {
            let equal = previous
                .as_ref()
                .zip(current.as_ref())
                .is_some_and(|(a, b)| oracle::equivalent(a, b));
            records[i].trial.semantics_valid &= equal;
            records[i - 1].trial.semantics_valid &= equal;
            previous = None;
        }
        cleanup_ok
    });
    for (i, record) in records.iter().enumerate() {
        println!(
            "TRIAL profile={} seed={} warmup=2048 index={} record={record:?}",
            i / 8,
            [0, 260096][i / 8],
            i % 8
        );
    }
    let mut valid = started == 16;
    for (index, pair) in records.chunks_exact(2).enumerate() {
        let result = difference(pair[0].trial, pair[1].trial);
        println!("PAIR index={index} direction=A-minus-B wall_cpu_us={result:?}");
        valid &= result.is_ok();
    }
    assert!(
        valid,
        "incomplete/invalid campaign; retain every record, no retry or acceptance claim"
    );
}

fn difference(left: Trial, right: Trial) -> Result<(i128, i128), &'static str> {
    if left.clock_present == right.clock_present {
        return Err("pair must contain both clock modes");
    }
    for trial in [left, right] {
        if trial.inputs != BATCH || trial.units != UNITS || trial.accepted != BATCH {
            return Err("incomplete actual unit batch");
        }
        if !trial.semantics_valid || !trial.period_valid {
            return Err("invalid semantics or Reference period");
        }
        if trial.fence_delta != trial.clock_present.then_some(UNITS) {
            return Err("invalid measured parent fence progression");
        }
    }
    let (left, right) = if left.clock_present {
        (left, right)
    } else {
        (right, left)
    };
    Ok((
        i128::from(left.wall_us.ok_or("missing wall interval")?)
            - i128::from(right.wall_us.ok_or("missing wall interval")?),
        i128::from(left.cpu_us.ok_or("missing thread CPU")?)
            - i128::from(right.cpu_us.ok_or("missing thread CPU")?),
    ))
}

fn settings() -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 8192;
    assert!(candidate.operation_profile().policy.fast_window_us > 270336);
    SettingsPort::new().apply(candidate).unwrap()
}

fn run_schedule(mut trial: impl FnMut(usize, bool) -> bool) -> usize {
    let mut started = 0;
    for i in 0..16 {
        let cleanup_confirmed = trial(i, ORDER[i % 8]);
        started += 1;
        if !cleanup_confirmed {
            break;
        }
    }
    started
}

#[path = "service_cost_spec/spec.rs"]
mod spec;
