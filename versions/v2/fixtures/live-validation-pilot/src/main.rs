//! One external operational pilot. No exchange client, feature calculator or admission path.
use live_validation_pilot::{transport::request, *};
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use v2_analysis_contracts::analysis_channel::decode_analysis;
use v2_runtime_core::*;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), String> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.len() == 3 && args[1] == "prepare" {
        if Path::new(&args[2]).exists() {
            return Err("REFUSE_EXISTING_SETTINGS".into());
        }
        let s = SettingsPort::new()
            .apply_persisted(pilot_candidate(), &FileSettingsRepository::new(&args[2]))
            .map_err(|e| format!("{e:?}"))?;
        println!(
            "{}",
            serde_json::json!({"revision":s.revision(),"fingerprint":s.fingerprint(),"horizon_us":s.candidate().operation_horizon_us,"recording":false})
        );
        return Ok(());
    }
    if ![5, 7].contains(&args.len()) || args[1] != "observe" {
        return Err("usage: prepare SETTINGS | observe SOCKET SETTINGS REPORT".into());
    }
    let deadline = if args.len() == 7 && args[5] == "--deadline-us" {
        Some(args[6].parse::<u64>().map_err(|_| "INVALID_DEADLINE")?)
    } else {
        None
    };
    observe(
        Path::new(&args[2]),
        Path::new(&args[3]),
        Path::new(&args[4]),
        deadline,
    )
}
fn snapshot(socket: &Path) -> Result<OperatorSnapshot, String> {
    decode_operator_snapshot(&request(socket, "SNAPSHOT")?)
        .map_err(|_| "INVALID_OPERATOR_SNAPSHOT".into())
}
fn observe(
    socket: &Path,
    settings: &Path,
    report: &Path,
    deadline: Option<u64>,
) -> Result<(), String> {
    if deadline.is_some_and(|end| now() >= end) {
        return Err("ORIGINAL_WINDOW_ENDED".into());
    }
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(settings))
        .map_err(|e| format!("{e:?}"))?
        .ok_or("NO_SETTINGS")?;
    let mut enabled = false;
    let mut anchor = None;
    if let Err(e) = lifecycle::activate(|command| {
        request(socket, command)?;
        if command == "MARKET_TOGGLE" {
            enabled = true;
            anchor = Some((now(), Instant::now()));
        }
        Ok(())
    }) {
        if enabled {
            let _ = lifecycle::retire(|command| request(socket, command).map(|_| ()));
        }
        return Err(e.into());
    }
    let (captured_at, started) = anchor.ok_or("CAPTURE_NOT_ENABLED")?;
    let end = deadline.unwrap_or(captured_at + PILOT_US);
    let remaining = end.saturating_sub(captured_at);
    let mut pilot = Pilot::new(s.clone(), end - PILOT_US)?;
    let mut last_state = String::new();
    let mut last_reason = String::new();
    let mut last_analysis = String::new();
    let mut analytical_errors = 0usize;
    let mut sample_errors = 0usize;
    let mut last_context = String::new();
    let outcome = (|| -> Result<String, String> {
        while started.elapsed() < Duration::from_micros(remaining) {
            let turn = Instant::now();
            let snap = match snapshot(socket) {
                Ok(v) => v,
                Err(_) => {
                    sample_errors += 1;
                    if sample_errors > 10 {
                        return Ok("TRANSPORT_FAILURE".into());
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            };
            if snap.applied_revision != Some(s.revision())
                || snap.applied_fingerprint != Some(s.fingerprint())
                || snap.operation_horizon_us != s.candidate().operation_horizon_us
                || snap.applied_pair != s.pair().as_str()
            {
                return Ok("SETTINGS_CHANGED".into());
            }
            last_state = snap.market_state.clone();
            last_reason = snap.market_reason.clone();
            last_context = snap.context_readiness.clone();
            let mut sample = Sample::empty(now(), s.revision(), s.fingerprint());
            sample.events = snap.market_events;
            sample.canonical_revision = snap.canonical_revision;
            sample.generation = snap.market_source_generation;
            sample.sequence = snap.market_last_sequence;
            sample.bid_levels = snap.retained_bid_levels;
            sample.ask_levels = snap.retained_ask_levels;
            sample.context_observed = snap.context_observed_samples;
            sample.context_missing = snap.context_missing_samples;
            sample.deadline_misses = snap.deadline_misses;
            sample.source_age_us = snap.market_last_event_age_us;
            sample.canonical_p95_us = snap.canonical_processing_latency.p95_us;
            sample.end_to_end_p95_us = snap.end_to_end_latency.p95_us;
            sample.streaming = snap.market_state.eq_ignore_ascii_case("streaming");
            sample.context_ready = snap.context_readiness.eq_ignore_ascii_case("ready");
            match request(socket, "ANALYSIS")
                .and_then(|w| decode_analysis(&w).map_err(|_| "INVALID_ANALYSIS"))
            {
                Ok(v) => {
                    if v.settings_revision != Some(s.revision())
                        || v.settings_fingerprint != Some(s.fingerprint())
                    {
                        return Ok("SETTINGS_CHANGED".into());
                    }
                    if let Some(a) = v.sections.assessment {
                        last_analysis = format!("{} / {}", a.status, a.reason);
                        if let Some(m) = a.metrics {
                            sample.analysis_owned_bytes = Some(m.owned_bytes);
                            if let Some(l) = m.learning.and_then(|x| x.lifecycle) {
                                sample.learner_requested_bytes = Some(l.requested_bytes);
                                sample.mature = Some(l.mature);
                                sample.pending = Some(l.pending);
                                sample.excluded = Some(l.excluded);
                            }
                        }
                    }
                }
                Err(_) => analytical_errors += 1,
            }
            if pilot.samples().len() % 60 == 0 {
                println!(
                    "{}",
                    serde_json::json!({"elapsed_seconds":started.elapsed().as_secs(),"events":sample.events,"canonical_revision":sample.canonical_revision,"generation":sample.generation,"book":[sample.bid_levels,sample.ask_levels],"state":last_state,"context":last_context,"analysis":last_analysis,"canonical_p95_us":sample.canonical_p95_us,"learner_requested_bytes":sample.learner_requested_bytes})
                );
            }
            if now() > pilot.deadline_us() {
                break;
            }
            pilot.push(sample)?;
            if source_has_failed(
                &last_state,
                &last_reason,
                pilot.samples().last().map_or(0, |x| x.events),
                started.elapsed().as_secs(),
            ) {
                return Ok("SOURCE_UNAVAILABLE".into());
            }
            if let Some(delay) = Duration::from_secs(1).checked_sub(turn.elapsed()) {
                std::thread::sleep(delay);
            }
        }
        Ok("COMPLETED".into())
    })();
    let stopped = lifecycle::retire(|command| request(socket, command).map(|_| ()));
    let outcome = outcome.unwrap_or_else(|e| e);
    let result = serde_json::json!({"schema_version":1,"window_deadline_us":end,"operational_outcome":outcome,"predictive_disposition":pilot.disposition(),"predictive_scores":null,"comparison_pairs":null,"elapsed_seconds":started.elapsed().as_secs_f64(),"revision":s.revision(),"fingerprint":s.fingerprint(),"horizon_us":s.candidate().operation_horizon_us,"settings_bytes":s.requested_allocation_bytes(),"observer_requested_bytes":pilot.requested_bytes(),"last_market_state":last_state,"last_market_reason":last_reason,"last_context":last_context,"last_analysis":last_analysis,"analytical_errors":analytical_errors,"sample_errors":sample_errors,"lifecycle_stop_ok":stopped.is_ok(),"samples":pilot.samples()});
    let bytes = serde_json::to_vec(&result).map_err(|_| "REPORT_ENCODE")?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("REPORT_BUDGET".into());
    }
    std::fs::write(report, &bytes).map_err(|_| "REPORT_WRITE")?;
    println!(
        "{}",
        serde_json::json!({"finished":true,"outcome":outcome,"elapsed_seconds":started.elapsed().as_secs(),"samples":pilot.samples().len(),"predictive_disposition":pilot.disposition()})
    );
    Ok(())
}
