//! `v2-signal-shadow`: V2-6 entry signals offered to the V2-7 Risk engine
//! on public Binance data. Reads public market data only. It has no account
//! access and cannot send an order: there is no order adapter in this binary.
mod feeds;
mod live;
mod position;

use std::path::PathBuf;
use v2_risk_shadow::Store;
use v2_signal_shadow::CandidateStore;

const USAGE: &str =
    "usage: v2-signal-shadow --data-dir <dir> [--duration-secs N] [--measure-utility]";

fn argument(name: &str) -> Option<String> {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == name {
            return arguments.next();
        }
    }
    None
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
        measure_utility: std::env::args().any(|argument| argument == "--measure-utility"),
    };
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let path = directory.join("signal-shadow.sqlite");
    let mut store = Store::open(&path).map_err(|e| e.to_string())?;
    let mut candidates = CandidateStore::open(&path).map_err(|e| e.to_string())?;
    println!("V2-6 signals + V2-7 Risk shadow: public data, simulated fills, no orders");
    println!("sqlite: {}", path.display());
    live::run(&mut store, &mut candidates, &options)?;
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
