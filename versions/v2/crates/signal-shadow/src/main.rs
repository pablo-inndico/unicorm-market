//! `v2-signal-shadow`: V2-6 entry signals offered to the V2-7 Risk engine
//! on public Binance data. Reads public market data only. It has no account
//! access and cannot send an order: there is no order adapter in this binary.
mod feeds;
mod lab;
mod live;
mod position;
mod report;

use std::path::PathBuf;
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_risk_shadow::Store;
use v2_signal_shadow::CandidateStore;

const USAGE: &str = "usage: v2-signal-shadow --data-dir <dir> [--duration-secs N] [--measure-vetoed] \
     [--operation-settings <file>]";

fn argument(name: &str) -> Option<String> {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == name {
            return arguments.next();
        }
    }
    None
}

/// Loads, validates and seals the operation settings of this process: the
/// documented defaults, replaced by the keys of the operator's file. The
/// snapshot never changes while the process runs.
fn operation_settings(candidates: &CandidateStore) -> Result<SharedOperationSnapshot, String> {
    let candidate = match argument("--operation-settings") {
        Some(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            OperationCandidate::parse(&text).map_err(|e| format!("{path}: {e:?}"))?
        }
        None => OperationCandidate::default(),
    };
    candidate
        .validate()
        .map_err(|e| format!("operation settings: {e:?}"))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.unwrap_or_default().as_micros() as u64;
    let revision = candidates.settings_revision(&candidate, now);
    let revision = revision.map_err(|e| e.to_string())?;
    let snapshot = candidate.accept(revision).map_err(|e| format!("{e:?}"))?;
    println!(
        "operation settings: revision {} fingerprint {:016x}",
        snapshot.revision(),
        snapshot.fingerprint()
    );
    Ok(snapshot)
}

fn start() -> Result<(), String> {
    let directory = argument("--data-dir").map(PathBuf::from).ok_or(USAGE)?;
    let duration_secs = match argument("--duration-secs") {
        Some(text) => text
            .parse::<u64>()
            .map_err(|_| "--duration-secs needs whole seconds")?,
        None => 900,
    };
    let options = live::Options {
        duration_us: duration_secs * 1_000_000,
        measure_vetoed: std::env::args().any(|argument| argument == "--measure-vetoed"),
    };
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let path = directory.join("signal-shadow.sqlite");
    let mut store = Store::open(&path).map_err(|e| e.to_string())?;
    let mut candidates = CandidateStore::open(&path).map_err(|e| e.to_string())?;
    println!("V2-6 signals + V2-7 Risk shadow: public data, simulated fills, no orders");
    println!("sqlite: {}", path.display());
    let settings = operation_settings(&candidates)?;
    live::run(&mut store, &mut candidates, &options, settings)?;
    let s = store.summary().map_err(|e| e.to_string())?;
    println!(
        "all runs: {} trade(s), {} target, {} stop, net {:+.4}, costs {:.4}, cost divergences {}",
        s.trades, s.targets, s.stops, s.net_quote, s.cost_quote, s.cost_divergences
    );
    Ok(())
}

fn main() {
    if let Err(error) = start() {
        eprintln!("v2-signal-shadow: {error}");
        std::process::exit(1);
    }
}
