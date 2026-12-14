//! Existing operator connection only, at human cadence; all work is external.
mod local;
use latency_profile_comparison::*;
use live_validation_pilot::{lifecycle, transport::request};
use serde_json::json;
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use v2_runtime_core::*;
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), String> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.len() == 3 && args[1] == "local" {
        println!("{}", local::run(Path::new(&args[2]))?);
        return Ok(());
    }
    if args.len() != 5 || args[1] != "observe" {
        return Err("usage: local SETTINGS | observe SOCKET SETTINGS REPORT".into());
    }
    observe(
        Path::new(&args[2]),
        Path::new(&args[3]),
        Path::new(&args[4]),
    )
}
fn observe(socket: &Path, settings: &Path, report: &Path) -> Result<(), String> {
    let expected = SettingsPort::new()
        .restore(&FileSettingsRepository::new(settings))
        .map_err(|e| format!("{e:?}"))?
        .ok_or("NO_SETTINGS")?;
    check_settings(&expected)?;
    let mut enabled = false;
    let mut started = Instant::now();
    if expected.requested_allocation_bytes().ok_or("SETTINGS_SIZE")? > 128 * 1024 {
        return Err("SETTINGS_SIZE".into());
    }
    let mut rows = Vec::<Box<str>>::with_capacity(MAX_SAMPLES);
    let mut errors = 0;
    let mut first_traffic = false;
    let outcome = (|| -> Result<String, String> {
        lifecycle::activate(|c| {
            request(socket, c)?;
            if c == "MARKET_TOGGLE" {
                enabled = true;
                started = Instant::now();
            }
            Ok(())
        })?;
        while started.elapsed() < Duration::from_secs(SECONDS) {
            let turn = Instant::now();
            let wire = request(socket, "SNAPSHOT")?;
            if wire.len() > 64 * 1024 { return Err("DECODE_BUDGET".into()); }
            let s = decode_operator_snapshot(&wire).map_err(|_| "INVALID_OPERATOR_SNAPSHOT")?;
            if !check_snapshot(&s, &expected) {
                return Err("SETTINGS_CHANGED".into());
            }
            first_traffic |=
                s.market_source_generation > 0 && s.market_last_sequence > 0 && s.market_events > 1;
            if started.elapsed().as_secs() >= 30 && !first_traffic {
                return Err("SOURCE_UNAVAILABLE".into());
            }
            if rows.len() >= MAX_SAMPLES {
                return Err("SAMPLE_BUDGET".into());
            }
            let source_failed = live_validation_pilot::source_has_failed(
                &s.market_state, &s.market_reason, s.market_events, started.elapsed().as_secs());
            rows.push(pack_row(json!({"elapsed_ms":started.elapsed().as_millis(),"observed_at_us":local::now(),
                "settings_revision":s.applied_revision,"settings_fingerprint":s.applied_fingerprint,
                "state":s.market_state,"reason":s.market_reason,"events":s.market_events,
                "revision":s.canonical_revision,"generation":s.market_source_generation,
                "sequence":s.market_last_sequence,"gaps":s.market_gaps,
                "book":[s.retained_bid_levels,s.retained_ask_levels],"deadline_misses":s.deadline_misses,
                "source":distribution(s.source_receive_latency),
                "local_residence":distribution(s.canonical_processing_latency),
                "end_to_end":distribution(s.end_to_end_latency),
                "request_headers_rtt":distribution(s.open_interest_request_latency),
                "evidence_residence":distribution(s.evidence_processing_latency),
                "public_receive":distribution(s.futures_public_receive_latency),
                "market_receive":distribution(s.futures_market_receive_latency),
                "spot_receive":distribution(s.spot_receive_latency),
                "evidence_queue":queue(s.evidence_queue),"recorder_queue":queue(s.recorder_queue),
                "publication_queue":queue(s.publication_queue),"persistence_queue":queue(s.persistence_queue),
                "diagnostics_queue":queue(s.diagnostics_queue),"context_missing":s.context_missing_samples,
                "context_observed":s.context_observed_samples,"source_age_us":s.market_last_event_age_us}))?);
            if source_failed { return Err("SOURCE_UNAVAILABLE".into()); }
            if rows.len() % 30 == 0 {
                println!(
                    "{}",
                    json!({"elapsed_seconds":started.elapsed().as_secs(),"events":s.market_events,
                    "local_p95_us":s.canonical_processing_latency.p95_us,"source_p95_us":s.source_receive_latency.p95_us})
                );
            }
            std::thread::sleep(Duration::from_secs(1).saturating_sub(turn.elapsed()));
        }
        Ok("COMPLETED".into())
    })();
    let elapsed = started.elapsed().as_secs_f64();
    if enabled {
        if lifecycle::retire(|c| request(socket, c).map(|_| ())).is_err() {
            errors += 1;
        }
    }
    let outcome = outcome.unwrap_or_else(|e| e);
    let header = serde_json::to_string(&json!({"outcome":outcome,"elapsed_seconds":elapsed,
        "shutdown_errors":errors,"predictive_disposition":"INCONCLUSIVE",
        "retained_row_capacity":rows.capacity(),"retained_payload_bytes":rows.iter().map(|r|r.len()).sum::<usize>(),
        "settings_requested_bytes":expected.requested_allocation_bytes()}))
    .map_err(|e| e.to_string())?;
    if header.len() + rows.iter().map(|r|r.len()+1).sum::<usize>() + 32 > MAX_BYTES {
        return Err("EVIDENCE_BUDGET".into());
    }
    let mut file = std::fs::File::create(report).map_err(|e| e.to_string())?;
    write!(file,"{},\"samples\":[", &header[..header.len()-1]).map_err(|e|e.to_string())?;
    for (i,row) in rows.iter().enumerate() {
        if i>0 { file.write_all(b",").map_err(|e|e.to_string())?; }
        file.write_all(row.as_bytes()).map_err(|e|e.to_string())?;
    }
    file.write_all(b"]}").map_err(|e|e.to_string())?;
    if outcome != "COMPLETED" {
        return Err(outcome.to_owned());
    }
    Ok(())
}
