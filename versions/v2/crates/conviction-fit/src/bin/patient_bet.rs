//! Replays positions whose point is fixed and that are watched at the
//! scale of their own forecast (`horizon::patient`). RESEARCH ONLY.
//! Usage: `v2-patient-bet <minutes.csv> <funding.csv> <report.md>`.
use std::fmt::Write as _;

use v2_conviction_fit::horizon::channel::{RANGES, bets, channels, extend};
use v2_conviction_fit::horizon::hypothesis::{BetKeys, Board, Score, bet};
use v2_conviction_fit::horizon::live::Lived;
use v2_conviction_fit::horizon::patient::{PatientKeys, arrival, patient, scaled};
use v2_conviction_fit::horizon::windows::read;
use v2_conviction_fit::horizon::{funding, minutes};

const USD: f64 = 500.0 / 10_000.0;
const BEFORE: usize = 12;
/// The last minutes, which judge: a year.
const JUDGE: usize = 525_600;
const SHIFTS: usize = 200;

fn net(trades: &[Lived]) -> f64 {
    trades.iter().map(|t| t.trade.net_bps()).sum::<f64>() * USD
}

fn row(trades: &[Lived]) -> String {
    let mut held: Vec<usize> = trades
        .iter()
        .map(|t| t.trade.closed - t.trade.opened)
        .collect();
    held.sort_unstable();
    format!(
        "{} | {} | {} | {:+.2} | {:.2} | {:+.2}",
        trades.len(),
        trades.iter().filter(|t| t.trade.net_bps() > 0.0).count(),
        held.get(held.len() / 2).copied().unwrap_or(0),
        trades.iter().map(|t| t.trade.gross_bps).sum::<f64>() * USD,
        trades.iter().map(|t| t.trade.cost_bps).sum::<f64>() * USD,
        net(trades)
    )
}

const HEAD: &str = "Choose: n | wins | median min | gross $ | costs $ | net $ | Judge: n | wins | median min | gross $ | costs $ | net $ |\n";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, candles, rates, out] = args.as_slice() else {
        eprintln!("usage: v2-patient-bet <minutes.csv> <funding.csv> <report.md>");
        std::process::exit(2);
    };
    let candles = minutes(candles).expect("minutes");
    let rates = funding(rates, &candles).expect("funding");
    let drawn = channels(&candles);
    let table = extend(&read(&candles), &drawn);
    let fitted = bets(&candles, &table, &drawn, BEFORE);
    let own = scaled(&candles, &table, &drawn, BEFORE);
    let s = table.volatility.clone();
    drop(table);
    let end = candles.len();
    let judge = end - JUDGE;
    let (choose, judged) = ((fitted.first, judge), (judge, end));
    let board = Board {
        minutes: &candles,
        volatility: &s,
        funding: &rates,
        channels: &drawn,
        bets: &fitted,
        fee_bps: 5.0,
    };
    let go = |span, keys, shift| patient(&board, &own, span, keys, shift);
    let mut text = format!(
        "# Positions watched at the scale of their forecast\n\n{end} minutes; keys chosen before {}, judged after (open_ms). 500 USDT each.\n\n## Rules\n\n`Doubt`: closes when the ranges of its scale state that much against it, in usual moves; None is never asked. `Stretch`: planned times it may last. `Room`: least distance to the stop, in usual moves of the planned time.\n\n| Enter | Score | Doubt | Stretch | Room | {HEAD}|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
        candles[judge].open_ms
    );
    let mut best: [Option<(f64, PatientKeys)>; 2] = [None, None];
    for enter in [2.0, 3.0, 4.0] {
        for score in [Score::Risk, Score::Time] {
            for (stretch, room) in [1, 2, 4]
                .into_iter()
                .flat_map(|x| [0.0, 1.0, 2.0].map(|r| (x, r)))
            {
                for doubt in [None, Some(0.0), Some(0.02), Some(0.05)] {
                    let keys = PatientKeys {
                        enter,
                        score,
                        doubt,
                        stretch,
                        room,
                    };
                    let (c, j) = (go(choose, keys, 0), go(judged, keys, 0));
                    let _ = writeln!(
                        text,
                        "| {enter} | {score:?} | {doubt:?} | {stretch} | {room} | {} | {} |",
                        row(&c),
                        row(&j)
                    );
                    let slot = &mut best[usize::from(doubt.is_some())];
                    if c.len() >= 100 && slot.is_none_or(|(most, _)| net(&c) > most) {
                        *slot = Some((net(&c), keys));
                    }
                }
            }
        }
    }
    for (kept, keys) in best.into_iter().flatten() {
        let step = JUDGE / (SHIFTS + 1);
        let real = go(judged, keys, 0);
        let mut nets: Vec<f64> = (1..=SHIFTS)
            .map(|k| net(&go(judged, keys, k * step)))
            .collect();
        nets.sort_by(f64::total_cmp);
        let above = nets.iter().filter(|n| **n >= net(&real)).count();
        let _ = writeln!(
            text,
            "\nChosen {keys:?}, choose net {kept:+.2} $. Judge: {}. The same statements at the wrong time: median {:+.2} $, 5 % {:+.2}, 95 % {:+.2}; as good {above} of {SHIFTS}.",
            row(&real),
            nets[SHIFTS / 2],
            nets[SHIFTS / 20],
            nets[SHIFTS - SHIFTS / 20]
        );
    }
    let _ = writeln!(
        text,
        "\n## The same entries watched by every range each minute\n\n| Enter | Score | {HEAD}|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    );
    for enter in [1.5, 2.0, 3.0, 4.0] {
        for score in [Score::Risk, Score::Time] {
            let keys = BetKeys {
                enter,
                score,
                replan: true,
                stops: false,
                patience: 0.0,
            };
            let _ = writeln!(
                text,
                "| {enter} | {score:?} | {} | {} |",
                row(&bet(&board, choose, keys, 0)),
                row(&bet(&board, judged, keys, 0))
            );
        }
    }
    text.push_str("\n## Does the price get to the point?\n\nEvery opening of the rule nobody watches with enter 2, score Risk and stretch 1, without its stop. Against: the deepest move the other way before the point, or in the whole span when it never came, in distances to the point.\n\n| Planned min | Openings | In time | In twice | In four | In ten | Never in ten | Mean point bps | Against, median when it came | Against, median when it never came |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let keys = PatientKeys {
        enter: 2.0,
        score: Score::Risk,
        doubt: None,
        stretch: 1,
        room: 0.0,
    };
    let opened: Vec<Lived> = [choose, judged]
        .into_iter()
        .flat_map(|span| go(span, keys, 0))
        .collect();
    for (i, range) in RANGES.iter().enumerate() {
        let cases: Vec<(Option<f64>, f64, f64)> = opened
            .iter()
            .map(|l| &l.trade)
            .filter(|t| t.horizon == range / 2 && t.opened + 5 * range < end)
            .filter_map(|t| {
                let at = t.opened - 1;
                let b = board.bets(at, at, t.side).find(|b| b.index == i)?;
                let (when, against) = arrival(&candles, at, &b, 10);
                Some((when, against, b.reward))
            })
            .collect();
        if cases.is_empty() {
            continue;
        }
        let n = cases.len() as f64;
        let within = |x: f64| {
            let hits = cases.iter().filter(|c| c.0.is_some_and(|w| w <= x)).count();
            hits as f64 / n * 100.0
        };
        let median = |came: bool| {
            let mut all: Vec<f64> = cases
                .iter()
                .filter(|c| c.0.is_some() == came)
                .map(|c| c.1)
                .collect();
            all.sort_by(f64::total_cmp);
            all.get(all.len() / 2).copied().unwrap_or(0.0)
        };
        let _ = writeln!(
            text,
            "| {} | {} | {:.0} % | {:.0} % | {:.0} % | {:.0} % | {:.0} % | {:.1} | {:.2} | {:.2} |",
            range / 2,
            cases.len(),
            within(1.0),
            within(2.0),
            within(4.0),
            within(10.0),
            100.0 - within(10.0),
            cases.iter().map(|c| c.2).sum::<f64>() / n,
            median(true),
            median(false)
        );
    }
    if let Some((_, keys)) = best[1] {
        text.push_str("\n## Every position of the chosen watched rule, the months that chose and the judged year\n\n| # | Side | Open ms | Planned min | Held min | Entry | Exit | Gross $ | Costs $ | Net $ | Closed by | Looks | Last support |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
        let all = [choose, judged]
            .into_iter()
            .flat_map(|span| go(span, keys, 0));
        for (i, l) in all.enumerate() {
            let t = &l.trade;
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {:.2} | {:.2} | {:+.3} | {:.3} | {:+.3} | {} | {} | {:+.3} |",
                i + 1,
                if t.side > 0.0 { "long" } else { "short" },
                candles[t.opened].open_ms,
                t.horizon,
                t.closed - t.opened,
                t.entry,
                t.exit,
                t.gross_bps * USD,
                t.cost_bps * USD,
                t.net_bps() * USD,
                t.how,
                l.plans.len(),
                l.plans.last().map_or(0.0, |p| p.2)
            );
        }
    }
    std::fs::write(out, text).expect("report written");
}
