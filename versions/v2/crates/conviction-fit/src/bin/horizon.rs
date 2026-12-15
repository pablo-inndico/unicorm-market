//! Fits and replays the plans of `horizon` on a year of public minutes.
//! RESEARCH ONLY. Usage: `v2-horizon-fit <minutes.csv> <funding.csv>
//! <report.md>`.
use std::fmt::Write as _;

use v2_conviction_fit::horizon::forecast::{MONTH, correlation, target, walk};
use v2_conviction_fit::horizon::plan::{Keys, Trade, run};
use v2_conviction_fit::horizon::rule::{Rule, random_side};
use v2_conviction_fit::horizon::windows::read;
use v2_conviction_fit::horizon::{HORIZONS, Minute};

const FEE_BPS: f64 = 5.0;
const NOTIONAL: f64 = 500.0;
/// Training months before the first forecast, and months that choose.
const BEFORE: usize = 4;
const CHOOSE: usize = 4;

fn numbers(path: &str) -> Vec<Vec<f64>> {
    std::fs::read_to_string(path)
        .expect("csv")
        .lines()
        .map(|l| l.split(',').filter_map(|x| x.parse().ok()).collect())
        .collect()
}

fn total(trades: &[Trade]) -> (usize, usize, f64, f64, f64) {
    let usd = |bps: f64| bps / 10_000.0 * NOTIONAL;
    (
        trades.len(),
        trades.iter().filter(|t| t.net_bps() > 0.0).count(),
        usd(trades.iter().map(|t| t.gross_bps).sum()),
        usd(trades.iter().map(|t| t.cost_bps).sum()),
        usd(trades.iter().map(Trade::net_bps).sum()),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, candles, rates, out] = args.as_slice() else {
        eprintln!("usage: v2-horizon-fit <minutes.csv> <funding.csv> <report.md>");
        std::process::exit(2);
    };
    let minutes: Vec<Minute> = numbers(candles)
        .into_iter()
        .filter(|f| f.len() == 8)
        .map(|f| Minute {
            open_ms: f[0] as u64,
            open: f[1],
            high: f[2],
            low: f[3],
            close: f[4],
            quote: f[6],
            buy_share: if f[5] > 0.0 { f[7] / f[5] } else { 0.5 },
        })
        .collect();
    let mut funding = vec![0.0; minutes.len()];
    for rate in numbers(rates) {
        let at = (rate[0] as u64).saturating_sub(minutes[0].open_ms) / 60_000;
        if let Some(cell) = funding.get_mut(at as usize) {
            *cell = rate[1];
        }
    }
    let table = read(&minutes);
    let forecast = walk(&minutes, &table, BEFORE);
    let judge = forecast.first + CHOOSE * MONTH;
    let mut text = format!(
        "# Plans with a target and a time, {} minutes\n\nForecast from minute {} (lambda per month {:?}); keys chosen before minute {judge} (open_ms {}), judged after.\n\n| Horizon min | Correlation, choose | Correlation, judge |\n|---|---|---|\n",
        minutes.len(),
        forecast.first,
        forecast.lambdas,
        minutes[judge].open_ms,
    );
    for (i, h) in HORIZONS.iter().enumerate() {
        let skill = |from: usize, to: usize| {
            let pairs: Vec<(f64, f64)> = (from..to)
                .filter_map(|t| {
                    let f = forecast.cells.get(t - forecast.first)?[i];
                    Some((f64::from(f), target(&minutes, &table.volatility, t, *h)?))
                })
                .collect();
            correlation(&pairs)
        };
        let _ = writeln!(
            text,
            "| {h} | {:+.4} | {:+.4} |",
            skill(forecast.first, judge),
            skill(judge, minutes.len())
        );
    }
    text.push_str("\n| Enter | Target | Stop | Void | Choose: n | net $ | Judge: n | wins | gross $ | costs $ | net $ |\n|---|---|---|---|---|---|---|---|---|---|---|\n");
    let mut best: Option<(f64, Keys)> = None;
    let go = |from, to, keys| {
        run(
            &minutes,
            &table.volatility,
            &funding,
            &forecast,
            (from, to),
            keys,
            FEE_BPS,
        )
    };
    for enter in [1.0, 1.5, 2.0, 3.0] {
        for target in [None, Some(1.0)] {
            for stop in [None, Some(1.0)] {
                for void in [None, Some(0.0), Some(10.0)] {
                    let keys = Keys {
                        enter,
                        target,
                        stop,
                        void,
                    };
                    let c = total(&go(forecast.first, judge, keys));
                    let j = total(&go(judge, minutes.len(), keys));
                    let _ = writeln!(
                        text,
                        "| {enter} | {target:?} | {stop:?} | {void:?} | {} | {:+.2} | {} | {} | {:+.2} | {:.2} | {:+.2} |",
                        c.0, c.4, j.0, j.1, j.2, j.3, j.4
                    );
                    if c.0 >= 30 && best.is_none_or(|(net, _)| c.4 > net) {
                        best = Some((c.4, keys));
                    }
                }
            }
        }
    }
    // The rule: keys, choose and judge results, then both against chance.
    text.push_str("\n| Agree | Absorbed | Room | Horizon | Target | Choose: n | net $ | Judge: n | wins | gross $ | costs $ | net $ |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    let mut ruled: Option<(f64, Rule, Keys)> = None;
    for agree in [0.8, 1.0] {
        for absorbed in [false, true] {
            for room in [false, true] {
                for horizon in [60, 120, 240, 390] {
                    let rule = Rule {
                        agree,
                        absorbed,
                        room,
                        horizon,
                    };
                    let sides = rule.forecast(&table);
                    for target in [None, Some(1.0)] {
                        let keys = Keys {
                            enter: 1.0,
                            target,
                            stop: Some(1.0),
                            void: None,
                        };
                        let part = |from, to| {
                            total(&run(
                                &minutes,
                                &table.volatility,
                                &funding,
                                &sides,
                                (from, to),
                                keys,
                                FEE_BPS,
                            ))
                        };
                        let (c, j) = (part(sides.first, judge), part(judge, minutes.len()));
                        let _ = writeln!(
                            text,
                            "| {agree} | {absorbed} | {room} | {horizon} | {target:?} | {} | {:+.2} | {} | {} | {:+.2} | {:.2} | {:+.2} |",
                            c.0, c.4, j.0, j.1, j.2, j.3, j.4
                        );
                        if ruled.is_none_or(|(net, _, _)| c.4 > net) {
                            ruled = Some((c.4, rule, keys));
                        }
                    }
                }
            }
        }
    }
    let mut chance = |name: &str,
                      sides: &v2_conviction_fit::horizon::forecast::Forecast,
                      keys: Keys| {
        let part = |f: &v2_conviction_fit::horizon::forecast::Forecast| {
            total(&run(
                &minutes,
                &table.volatility,
                &funding,
                f,
                (judge, minutes.len()),
                keys,
                FEE_BPS,
            ))
        };
        let own = part(sides);
        let mut nets: Vec<f64> = (0..1_000).map(|s| part(&random_side(sides, s)).4).collect();
        nets.sort_by(f64::total_cmp);
        let above = nets.iter().filter(|n| **n >= own.4).count();
        let _ = writeln!(
            text,
            "\nChance, {name}: judge net {:+.2} $ in {} positions; random side median {:+.2} $, 5 % {:+.2}, 95 % {:+.2}; chance does as well {above} of 1000.",
            own.4, own.0, nets[500], nets[50], nets[950]
        );
    };
    if let Some((_, keys)) = best {
        chance("forecast", &forecast, keys);
    }
    if let Some((net, rule, keys)) = ruled {
        chance(
            &format!("rule {rule:?} {keys:?} (choose {net:+.2} $)"),
            &rule.forecast(&table),
            keys,
        );
    }
    if let Some((net, keys)) = best {
        let _ = writeln!(
            text,
            "\nChosen on the first months ({net:+.2} $): {keys:?}\n\n| # | Side | Open ms | Planned min | Held min | Expected bps | Entry | Exit | Gross $ | Costs $ | Net $ | Closed by |\n|---|---|---|---|---|---|---|---|---|---|---|---|"
        );
        for (i, t) in go(forecast.first, minutes.len(), keys).iter().enumerate() {
            let usd = NOTIONAL / 10_000.0;
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {:.1} | {:.2} | {:.2} | {:+.3} | {:.3} | {:+.3} | {} |",
                i + 1,
                if t.side > 0.0 { "long" } else { "short" },
                minutes[t.opened].open_ms,
                t.horizon,
                t.closed - t.opened,
                t.expected_bps,
                t.entry,
                t.exit,
                t.gross_bps * usd,
                t.cost_bps * usd,
                t.net_bps() * usd,
                t.how
            );
        }
    }
    std::fs::write(out, text).expect("report written");
}
