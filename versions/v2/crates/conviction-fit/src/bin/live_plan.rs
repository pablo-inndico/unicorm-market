//! Replays positions that plan again every minute (`horizon::live`) over
//! years of public minutes. RESEARCH ONLY. Usage: `v2-live-plan
//! <minutes.csv> <funding.csv> <report.md> [entries.csv]`, the entries one
//! `name,open_ms,side` per line, in order.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use v2_conviction_fit::horizon::curve::{PARTS, SPANS, chance, curves, outcome};
use v2_conviction_fit::horizon::forecast::{MONTH, correlation};
use v2_conviction_fit::horizon::live::{LiveKeys, Lived, Market, Stop, live};
use v2_conviction_fit::horizon::windows::read;
use v2_conviction_fit::horizon::{funding, minutes};

const NOTIONAL: f64 = 500.0;
const BEFORE: usize = 12;
/// The last minutes, which judge: a year.
const JUDGE: usize = 525_600;
const SHIFTS: usize = 200;

struct Sum {
    n: usize,
    wins: usize,
    gross: f64,
    costs: f64,
    held: usize,
}

impl Sum {
    fn of(trades: &[Lived]) -> Self {
        let usd = NOTIONAL / 10_000.0;
        let mut held: Vec<usize> = trades
            .iter()
            .map(|t| t.trade.closed - t.trade.opened)
            .collect();
        held.sort_unstable();
        Self {
            n: trades.len(),
            wins: trades.iter().filter(|t| t.trade.net_bps() > 0.0).count(),
            gross: trades.iter().map(|t| t.trade.gross_bps).sum::<f64>() * usd,
            costs: trades.iter().map(|t| t.trade.cost_bps).sum::<f64>() * usd,
            held: held.get(held.len() / 2).copied().unwrap_or(0),
        }
    }

    fn net(&self) -> f64 {
        self.gross - self.costs
    }

    fn row(&self) -> String {
        format!(
            "{} | {} | {} | {:+.2} | {:.2} | {:+.2}",
            self.n,
            self.wins,
            self.held,
            self.gross,
            self.costs,
            self.net()
        )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: v2-live-plan <minutes.csv> <funding.csv> <report.md> [entries.csv]");
        std::process::exit(2);
    }
    let candles = minutes(&args[1]).expect("minutes");
    let rates = funding(&args[2], &candles).expect("funding");
    let table = read(&candles);
    let fitted = curves(&candles, &table, BEFORE);
    let s = table.volatility;
    let end = candles.len();
    let judge = end - JUDGE;
    let choose = (fitted.first, judge);
    let judged = (judge, end);
    let market = |shift| Market {
        minutes: &candles,
        volatility: &s,
        funding: &rates,
        curves: &fitted,
        shift,
        fee_bps: 5.0,
    };
    let mut text = format!(
        "# Plans read again every minute\n\n{end} minutes; first curve at {}, chosen before {}, judged after (open_ms).\n\n## Stated against observed chance, judged year\n\nEach side of each fifth minute, by the chance stated of the usual move before the opposite one.\n\n| Horizon min | Correlation choose | Correlation judge | Stated lowest tenth | Observed | Stated highest tenth | Observed |\n|---|---|---|---|---|---|---|\n",
        candles[fitted.first].open_ms, candles[judge].open_ms
    );
    let seen = |(from, to): (usize, usize)| -> Vec<(usize, Vec<f64>)> {
        (from..to)
            .step_by(5)
            .filter_map(|t| Some((t, outcome(&candles, &s, t)?)))
            .collect()
    };
    let (early, late) = (seen(choose), seen(judged));
    for (i, span) in SPANS.iter().enumerate() {
        let skill = |rows: &[(usize, Vec<f64>)]| {
            let pairs: Vec<(f64, f64)> = rows
                .iter()
                .filter_map(|(t, y)| {
                    let k = i * PARTS + 2;
                    Some((f64::from(fitted.cell(*t)?[k]), y[k]))
                })
                .collect();
            correlation(&pairs)
        };
        let mut stated: Vec<(f64, f64)> = late
            .iter()
            .flat_map(|(t, y)| {
                [(1.0, 0), (-1.0, 1)]
                    .map(|(side, k)| (chance(&fitted, *t, i, side), y[i * PARTS + k]))
            })
            .collect();
        stated.sort_by(|a, b| a.0.total_cmp(&b.0));
        let tenth = stated.len() / 10;
        let mean = |rows: &[(f64, f64)]| {
            let n = rows.len() as f64 / 100.0;
            let sum = |f: fn(&(f64, f64)) -> f64| rows.iter().map(f).sum::<f64>() / n;
            format!("{:.1} % | {:.1} %", sum(|r| r.0), sum(|r| r.1))
        };
        let _ = writeln!(
            text,
            "| {span} | {:+.4} | {:+.4} | {} | {} |",
            skill(&early),
            skill(&late),
            mean(&stated[..tenth]),
            mean(&stated[stated.len() - tenth..])
        );
    }
    text.push_str("\n## Rules\n\n| Enter | Power | Stop | Patience | Replan | Choose: n | wins | median min | gross $ | costs $ | net $ | Judge: n | wins | median min | gross $ | costs $ | net $ |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    let mut rules: Vec<LiveKeys> = Vec::new();
    for enter in [1.0, 1.5, 2.0, 3.0] {
        for power in [0.5, 1.0] {
            rules.push(LiveKeys {
                enter,
                power,
                stop: Stop::Entry,
                patience: 0.0,
                replan: false,
            });
            for stop in [Stop::Entry, Stop::Follow, Stop::Guard] {
                for patience in [0.0, 0.02, 0.05] {
                    rules.push(LiveKeys {
                        enter,
                        power,
                        stop,
                        patience,
                        replan: true,
                    });
                }
            }
        }
    }
    let mut best: [Option<(f64, LiveKeys)>; 2] = [None, None];
    for keys in rules {
        let c = Sum::of(&live(&market(0), choose, keys, None));
        let j = Sum::of(&live(&market(0), judged, keys, None));
        let _ = writeln!(
            text,
            "| {} | {} | {:?} | {} | {} | {} | {} |",
            keys.enter,
            keys.power,
            keys.stop,
            keys.patience,
            keys.replan,
            c.row(),
            j.row()
        );
        let slot = &mut best[usize::from(keys.replan)];
        if c.n >= 100 && slot.is_none_or(|(net, _)| c.net() > net) {
            *slot = Some((c.net(), keys));
        }
    }
    for (net, keys) in best.into_iter().flatten() {
        let own = Sum::of(&live(&market(0), judged, keys, None));
        let step = JUDGE / (SHIFTS + 1);
        let mut nets: Vec<f64> = (1..=SHIFTS)
            .map(|k| Sum::of(&live(&market(k * step), judged, keys, None)).net())
            .collect();
        nets.sort_by(f64::total_cmp);
        let above = nets.iter().filter(|n| **n >= own.net()).count();
        let _ = writeln!(
            text,
            "\nChosen {keys:?}, choose net {net:+.2} $. Judge: {}. The same curves at the wrong time: median {:+.2} $, 5 % {:+.2}, 95 % {:+.2}; as good {above} of {SHIFTS}.",
            own.row(),
            nets[SHIFTS / 2],
            nets[SHIFTS / 20],
            nets[SHIFTS - SHIFTS / 20]
        );
    }
    if let Some(path) = args.get(4) {
        let mut sets: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();
        for line in std::fs::read_to_string(path).expect("entries").lines() {
            let f: Vec<&str> = line.split(',').collect();
            let at: u64 = f[1].parse().expect("time");
            // The plan of the last closed minute, executed at the next open.
            let t = (at.saturating_sub(candles[0].open_ms) / 60_000) as usize;
            let side = if f[2] == "long" { 1.0 } else { -1.0 };
            sets.entry(f[0].to_owned()).or_default().push((t, side));
        }
        text.push_str("\n## The system's recorded entries, managed by each chosen rule\n\nEach entry on its own, at the full notional, so they overlap; `opposite` is the same entries with the other side.\n\n| Entries | Replan | Opposite | n | wins | median min | gross $ | costs $ | net $ |\n|---|---|---|---|---|---|---|---|---|\n");
        for (name, entries) in &sets {
            for (_, keys) in best.into_iter().flatten() {
                for flip in [1.0, -1.0] {
                    let each: Vec<Lived> = entries
                        .iter()
                        .flat_map(|(t, side)| {
                            live(&market(0), (*t, end), keys, Some(&[(*t, side * flip)]))
                        })
                        .collect();
                    let _ = writeln!(
                        text,
                        "| {name} | {} | {} | {} |",
                        keys.replan,
                        flip < 0.0,
                        Sum::of(&each).row()
                    );
                }
            }
        }
    }
    if let Some((_, keys)) = best[1] {
        text.push_str("\n## Every position of the chosen rule, the months that chose and the judged year\n\n| # | Side | Open ms | Held min | Entry | Exit | Gross $ | Costs $ | Net $ | Closed by | Plans: minute after opening, horizon, chance |\n|---|---|---|---|---|---|---|---|---|---|---|\n");
        let usd = NOTIONAL / 10_000.0;
        for (i, l) in [choose, judged]
            .into_iter()
            .flat_map(|span| live(&market(0), span, keys, None))
            .enumerate()
        {
            let t = &l.trade;
            let plans: Vec<String> = l
                .plans
                .iter()
                .map(|(at, span, p)| {
                    format!(
                        "{}:{span}:{:.0}%",
                        (at + 1).saturating_sub(t.opened),
                        p * 100.0
                    )
                })
                .collect();
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {:.2} | {:.2} | {:+.3} | {:.3} | {:+.3} | {} | {} |",
                i + 1,
                if t.side > 0.0 { "long" } else { "short" },
                candles[t.opened].open_ms,
                t.closed - t.opened,
                t.entry,
                t.exit,
                t.gross_bps * usd,
                t.cost_bps * usd,
                t.net_bps() * usd,
                t.how,
                plans.join(" ")
            );
        }
    }
    let _ = writeln!(
        text,
        "\nTraining months {BEFORE}, refitted every {MONTH} minutes; penalties {:?}.",
        fitted.lambdas
    );
    std::fs::write(&args[3], text).expect("report written");
}
