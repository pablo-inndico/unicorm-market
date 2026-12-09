//! `v2-risk-sim`: runs the deterministic Risk scenarios and prints a report.
//! No arguments, no network, no files, no real orders.
use v2_risk_simulation::{Session, catalogue, reference_terms, run_trade};

/// 2026-12-09 12:00 UTC, fixed so every run is identical.
const START_US: u64 = 20_796 * 86_400_000_000 + 43_200_000_000;

fn main() {
    println!("V2-7 Risk simulation (Shadow, deterministic, no real orders)");
    println!(
        "{:<24} {:<12} {:<44} {:>8} {:>9} {:>9} {:>8} {:>8} {:>8}",
        "scenario", "entry", "exit", "hold_s", "net", "net_bps", "beyond", "blind_s", "late_s"
    );
    let mut failed = false;
    for scenario in catalogue() {
        // Each scenario gets a fresh session so breakers do not interact.
        let mut session = Session::new(reference_terms(), START_US);
        match run_trade(&mut session, &scenario) {
            Ok(r) => println!(
                "{:<24} {:<12} {:<44} {:>8.1} {:>9.4} {:>9.2} {:>8.4} {:>8.1} {:>8.1}",
                r.name,
                format!("{:?}", r.entry_class),
                format!("{:?}", r.exit),
                r.holding_us as f64 / 1e6,
                r.net_quote,
                r.net_bps,
                r.loss_beyond_plan_quote,
                r.held_blind_us as f64 / 1e6,
                r.held_past_deadline_us as f64 / 1e6,
            ),
            Err(error) => {
                failed = true;
                println!("{:<24} plan not built: {error:?}", scenario.name);
            }
        }
    }
    println!("entry=Unavailable means: every safety and budget rule allows, and net utility");
    println!("cannot be evaluated yet (no calibrated first-passage authority). The scenario");
    println!("opens the position; the engine did not approve an entry.");
    if failed {
        std::process::exit(1);
    }
}
