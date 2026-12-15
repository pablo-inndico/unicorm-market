//! Replays positions that bet on the channel paying its risk best
//! (`horizon::hypothesis`) over years of public minutes. RESEARCH ONLY.
//! Usage: `v2-channel-bet <minutes.csv> <funding.csv> <report.md>`.
use std::fmt::Write as _;

use v2_conviction_fit::horizon::calibration::Calibration;
use v2_conviction_fit::horizon::channel::{PARTS, RANGES, bets, channels, extend, outcome, stated};
use v2_conviction_fit::horizon::forecast::correlation;
use v2_conviction_fit::horizon::hypothesis::{BetKeys, Board, Score, bet};
use v2_conviction_fit::horizon::live::Lived;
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, candles, rates, out] = args.as_slice() else {
        eprintln!("usage: v2-channel-bet <minutes.csv> <funding.csv> <report.md>");
        std::process::exit(2);
    };
    let candles = minutes(candles).expect("minutes");
    let rates = funding(rates, &candles).expect("funding");
    let drawn = channels(&candles);
    let table = extend(&read(&candles), &drawn);
    let fitted = bets(&candles, &table, &drawn, BEFORE);
    let s = table.volatility;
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
    let mut text = format!(
        "# Positions on the channel that pays its risk best\n\n{end} minutes; keys chosen before {}, judged after (open_ms).\n\n## Stated against observed, judged year\n\nBets whose channel holds the price, both sides, each fifth minute. Payoff in usual moves; chances restated by what they were worth before the judged year. The surest tenth: the bets with the highest chance, with their mean distance to the target and to the stop and what they paid.\n\n| Channel min | Time min | Payoff correlation choose | Judge | Stated chance, lowest tenth | Observed | Highest tenth | Observed | Surest: target bps | Stop bps | Paid bps before fees | Payoff bps of the best stated tenth: stated | Observed |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
        candles[judge].open_ms
    );
    let seen = |(from, to): (usize, usize)| -> Vec<(usize, Vec<f64>)> {
        (from..to)
            .step_by(5)
            .filter_map(|t| Some((t, outcome(&candles, &s, &drawn, t)?)))
            .collect()
    };
    let (early, late) = (seen(choose), seen(judged));
    let mut worth = Vec::new();
    for (i, range) in RANGES.iter().enumerate() {
        // Stated chance, observed, stated payoff, observed, usual bps,
        // target bps, stop bps.
        let read = |rows: &[(usize, Vec<f64>)]| -> Vec<[f64; 7]> {
            rows.iter()
                .filter(|(t, _)| drawn[*t][i].holds())
                .flat_map(|(t, y)| {
                    let channel = drawn[*t][i];
                    let usual = s[*t] * (*range as f64 / 2.0).sqrt() * 10_000.0;
                    [(1.0, 0), (-1.0, 2)]
                        .into_iter()
                        .filter_map(move |(side, k)| {
                            let k = i * PARTS + k;
                            let (chance, payoff) = stated(board.bets, *t, i, side)?;
                            let target = side * channel.edge(side, 0) * 10_000.0;
                            let stop = -side * channel.edge(-side, 0) * 10_000.0;
                            Some([chance, y[k], payoff, y[k + 1], usual, target, stop])
                        })
                })
                .collect()
        };
        let skill =
            |rows: &[[f64; 7]]| correlation(&rows.iter().map(|r| (r[2], r[3])).collect::<Vec<_>>());
        let before = read(&early);
        let calibration = Calibration::of(before.iter().map(|r| (r[0], r[1])).collect());
        let mut rows = read(&late);
        for r in &mut rows {
            r[0] = calibration.read(r[0]);
        }
        worth.push(calibration);
        let tenth = rows.len() / 10;
        let mean = |rows: &[[f64; 7]], f: fn(&[f64; 7]) -> f64| {
            rows.iter().map(f).sum::<f64>() / rows.len() as f64
        };
        let judge_skill = skill(&rows);
        rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let chances = [&rows[..tenth], &rows[rows.len() - tenth..]].map(|r| {
            format!(
                "{:.1} % | {:.1} %",
                mean(r, |x| x[0] * 100.0),
                mean(r, |x| x[1] * 100.0)
            )
        });
        let sure = &rows[rows.len() - tenth..];
        let sure = format!(
            "{:.1} | {:.1} | {:+.2}",
            mean(sure, |x| x[5]),
            mean(sure, |x| x[6]),
            mean(sure, |x| x[3] * x[4])
        );
        rows.sort_by(|a, b| a[2].total_cmp(&b[2]));
        let top = &rows[rows.len() - tenth..];
        let _ = writeln!(
            text,
            "| {range} | {} | {:+.4} | {judge_skill:+.4} | {} | {sure} | {:+.1} | {:+.1} |",
            range / 2,
            skill(&before),
            chances.join(" | "),
            mean(top, |x| x[2] * x[4]),
            mean(top, |x| x[3] * x[4])
        );
    }
    text.push_str("\n## Rules\n\n| Enter | Score | Replan | Stops follow | Patience | Choose: n | wins | median min | gross $ | costs $ | net $ | Judge: n | wins | median min | gross $ | costs $ | net $ |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    let mut best: [Option<(f64, BetKeys)>; 2] = [None, None];
    for enter in [1.0, 1.5, 2.0, 3.0] {
        for score in [Score::Risk, Score::Time] {
            let base = BetKeys {
                enter,
                score,
                replan: false,
                stops: false,
                patience: 0.0,
            };
            let mut rules = vec![base];
            for stops in [false, true] {
                rules.extend([0.0, 0.02, 0.05].map(|patience| BetKeys {
                    replan: true,
                    stops,
                    patience,
                    ..base
                }));
            }
            for keys in rules {
                let c = bet(&board, choose, keys, 0);
                let j = bet(&board, judged, keys, 0);
                let _ = writeln!(
                    text,
                    "| {enter} | {score:?} | {} | {} | {} | {} | {} |",
                    keys.replan,
                    keys.stops,
                    keys.patience,
                    row(&c),
                    row(&j)
                );
                let slot = &mut best[usize::from(keys.replan)];
                if c.len() >= 100 && slot.is_none_or(|(most, _)| net(&c) > most) {
                    *slot = Some((net(&c), keys));
                }
            }
        }
    }
    for (chosen, keys) in best.into_iter().flatten() {
        let own = bet(&board, judged, keys, 0);
        let step = JUDGE / (SHIFTS + 1);
        let mut nets: Vec<f64> = (1..=SHIFTS)
            .map(|k| net(&bet(&board, judged, keys, k * step)))
            .collect();
        nets.sort_by(f64::total_cmp);
        let above = nets.iter().filter(|n| **n >= net(&own)).count();
        let _ = writeln!(
            text,
            "\nChosen {keys:?}, choose net {chosen:+.2} $. Judge: {}. The same statements at the wrong time: median {:+.2} $, 5 % {:+.2}, 95 % {:+.2}; as good {above} of {SHIFTS}.",
            row(&own),
            nets[SHIFTS / 2],
            nets[SHIFTS / 20],
            nets[SHIFTS - SHIFTS / 20]
        );
    }
    if let Some((_, keys)) = best[1] {
        let trades: Vec<Lived> = [choose, judged]
            .into_iter()
            .flat_map(|span| bet(&board, span, keys, 0))
            .collect();
        text.push_str("\n## The board behind the last ten openings\n\n| Open ms | Side taken | Time min | Side | Reward bps | Risk bps | Reward / risk | Chance | Expected bps |\n|---|---|---|---|---|---|---|---|---|\n");
        for t in trades.iter().rev().take(10).map(|l| &l.trade) {
            for side in [1.0, -1.0] {
                for b in board.bets(t.opened - 1, t.opened - 1, side) {
                    let _ = writeln!(
                        text,
                        "| {} | {} | {} | {} | {:.1} | {:.1} | {:.2} | {:.0} % | {:+.1} |",
                        candles[t.opened].open_ms,
                        if t.side > 0.0 { "long" } else { "short" },
                        RANGES[b.index] / 2,
                        if side > 0.0 { "long" } else { "short" },
                        b.reward,
                        b.risk,
                        b.reward / b.risk,
                        worth[b.index].read(b.chance) * 100.0,
                        b.value
                    );
                }
            }
        }
        text.push_str("\n## Every position of the chosen rule, the months that chose and the judged year\n\n| # | Side | Open ms | Planned min | Held min | Entry | Exit | Gross $ | Costs $ | Net $ | Closed by | Plans: minute, time, chance |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
        for (i, l) in trades.iter().enumerate() {
            let t = &l.trade;
            let plans: Vec<String> = l
                .plans
                .iter()
                .map(|(at, span, p)| {
                    let index = RANGES.iter().position(|r| r / 2 == *span).unwrap_or(0);
                    format!(
                        "{}:{span}:{:.0}%",
                        (at + 1).saturating_sub(t.opened),
                        worth[index].read(*p) * 100.0
                    )
                })
                .collect();
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {:.2} | {:.2} | {:+.3} | {:.3} | {:+.3} | {} | {} |",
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
                plans.join(" ")
            );
        }
    }
    std::fs::write(out, text).expect("report written");
}
