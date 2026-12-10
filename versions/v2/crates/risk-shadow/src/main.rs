//! `v2-risk-shadow`: live Shadow of the Risk engine on public Binance data.
//! Reads public market data only. It has no account access and cannot send
//! an order: there is no order adapter in this binary.
mod live;

use std::path::PathBuf;
use v2_risk_shadow::Store;

fn argument(name: &str) -> Option<String> {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == name {
            return arguments.next();
        }
    }
    None
}

fn flag(name: &str) -> bool {
    std::env::args().skip(1).any(|argument| argument == name)
}

fn seconds(name: &str, default: u64) -> Result<u64, String> {
    match argument(name) {
        Some(text) => text
            .parse::<u64>()
            .map_err(|_| format!("{name} needs whole seconds")),
        None => Ok(default),
    }
}

fn start() -> Result<(), String> {
    let directory = argument("--data-dir")
        .map(PathBuf::from)
        .ok_or("usage: v2-risk-shadow --data-dir <dir> [--duration-secs N] [--cooldown-secs N] [--measurement] [--inject-faults] [--volatility-barriers]")?;
    let options = live::Options {
        duration_us: seconds("--duration-secs", 900)? * 1_000_000,
        cooldown_us: seconds("--cooldown-secs", 20)? * 1_000_000,
        measurement: flag("--measurement"),
        inject_faults: flag("--inject-faults"),
        volatility_barriers: flag("--volatility-barriers"),
    };
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let path = directory.join("risk-shadow.sqlite");
    let mut store = Store::open(&path).map_err(|e| e.to_string())?;
    println!("V2-7 Risk live shadow: public data, simulated fills, no orders");
    println!("sqlite: {}", path.display());
    live::run(&mut store, &options)?;
    let s = store.summary().map_err(|e| e.to_string())?;
    println!(
        "all runs: {} trade(s), {} target, {} stop, net {:+.4}, costs {:.4}, cost divergences {}",
        s.trades, s.targets, s.stops, s.net_quote, s.cost_quote, s.cost_divergences
    );
    Ok(())
}

fn main() {
    if let Err(error) = start() {
        eprintln!("v2-risk-shadow: {error}");
        std::process::exit(1);
    }
}
