//! A position whose point is fixed and whose time is not, watched at the
//! scale of its own forecast.
//!
//! Definition. Every range `j` has a second statement (`scaled`), fitted
//! only on readings of windows of at least `1 / SCALE` of its time: the
//! one-hour bet sees ten minutes and longer, never the last minute. A
//! position opens as in `hypothesis`, every window timing the entry. Then
//! - its target and its stop are the prices of the two edges at the open,
//!   the stop at least `room` usual moves of its planned time away, so
//!   that the way to the point fits inside it;
//! - it is asked again only each `1 / SCALE` of its time. `support` is the
//!   mean payoff stated for its side, in usual moves, over the ranges of
//!   at least half its time whose channel holds the price; it closes when
//!   `support <= -doubt` (`None`: never);
//! - the time may stretch to `stretch` times the one planned.
//!
//! Source: as `channel`; matching the sampling to the horizon, Müller et
//! al. (1997), "Volatilities of different time resolutions", Journal of
//! Empirical Finance 4(2-3). Hypothesis (operator, 2026-12-15): a move
//! against the position on a short range says nothing of a longer plan.
//! Validation as `hypothesis`, against positions nobody watches.
use super::channel::{Channel, PARTS, RANGES, outcome, stated};
use super::forecast::{Forecast, walk_on};
use super::hypothesis::{Bet, Board, Score};
use super::live::Lived;
use super::plan::Trade;
use super::windows::Table;
use super::{Minute, WINDOWS};

/// Looks per planned time, and the shortest window read, as its share.
pub const SCALE: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatientKeys {
    pub enter: f64,
    pub score: Score,
    pub doubt: Option<f64>,
    pub stretch: usize,
    pub room: f64,
}

/// The readings of `table` (`channel::extend`) that a plan of `span`
/// minutes may see.
#[must_use]
pub fn seen(width: usize, span: usize) -> Vec<usize> {
    let own = WINDOWS.len() * 5;
    let first = width - RANGES.len() * 4;
    (0..width)
        .filter(|i| {
            let minutes = if *i < own {
                WINDOWS[i / 5]
            } else if *i < first {
                usize::MAX
            } else {
                RANGES[(i - first) / 4]
            };
            minutes >= span.div_ceil(SCALE)
        })
        .collect()
}

/// The statements of every range, each fitted at its own scale.
#[must_use]
pub fn scaled(
    minutes: &[Minute],
    table: &Table,
    channels: &[[Channel; RANGES.len()]],
    months_before: usize,
) -> Forecast {
    let longest = RANGES[RANGES.len() - 1] / 2;
    let width = RANGES.len() * PARTS;
    let mut out = Forecast {
        first: 0,
        width,
        cells: Vec::new(),
        lambdas: Vec::new(),
        levels: Vec::new(),
    };
    for (i, range) in RANGES.iter().enumerate() {
        let keep = seen(table.width, range / 2);
        let mut cells = Vec::with_capacity(table.volatility.len() * keep.len());
        for t in 0..table.volatility.len() {
            let row = table.row(t);
            cells.extend(keep.iter().map(|k| row[*k]));
        }
        let own = Table {
            width: keep.len(),
            cells,
            volatility: table.volatility.clone(),
        };
        let part = walk_on(&own, months_before, PARTS, longest, &|t| {
            let all = outcome(minutes, &table.volatility, channels, t)?;
            Some(all[i * PARTS..(i + 1) * PARTS].to_vec())
        });
        if i == 0 {
            out.first = part.first;
            out.cells = vec![0.0; part.cells.len() / PARTS * width];
            out.levels = vec![vec![0.0; width]; part.levels.len()];
        }
        for (to, from) in out.cells.chunks_mut(width).zip(part.cells.chunks(PARTS)) {
            to[i * PARTS..(i + 1) * PARTS].copy_from_slice(from);
        }
        for (to, from) in out.levels.iter_mut().zip(&part.levels) {
            to[i * PARTS..(i + 1) * PARTS].copy_from_slice(from);
        }
        out.lambdas.extend(part.lambdas);
    }
    out
}

/// What the ranges of at least half of `span` state for `side`, in usual
/// moves; `None` when no channel of theirs holds the price.
#[must_use]
pub fn support(
    scaled: &Forecast,
    here: &[Channel; RANGES.len()],
    read: usize,
    span: usize,
    side: f64,
) -> Option<f64> {
    let said: Vec<f64> = (0..RANGES.len())
        .filter(|j| RANGES[*j] >= span && here[*j].holds())
        .filter_map(|j| stated(scaled, read, j, side).map(|(_, payoff)| payoff))
        .collect();
    (!said.is_empty()).then(|| said.iter().sum::<f64>() / said.len() as f64)
}

/// The bet opened at minute `t`, if one pays.
fn chosen(board: &Board<'_>, t: usize, read: usize, keys: PatientKeys) -> Option<Bet> {
    let round = 2.0 * board.fee_bps;
    [1.0, -1.0]
        .into_iter()
        .filter_map(|side| board.best(t, read, side, round, keys.score))
        .filter(|b| b.value >= keys.enter * round)
        .max_by(|a, b| a.value.total_cmp(&b.value))
}

struct Open {
    lived: Lived,
    target: f64,
    stop: f64,
}

/// Runs `from..to`, every statement read `shift` minutes late, wrapping
/// inside the run, for the chance control. The plans of a position keep
/// its support at each look in place of a chance.
#[must_use]
pub fn patient(
    board: &Board<'_>,
    scaled: &Forecast,
    (from, to): (usize, usize),
    keys: PatientKeys,
    shift: usize,
) -> Vec<Lived> {
    let minutes = board.minutes;
    let from = from.max(board.bets.first);
    let to = to.min(minutes.len()).min(board.bets.end());
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    let finish = |mut held: Open, at: usize, price: f64, how: &'static str| {
        let trade = &mut held.lived.trade;
        trade.closed = at;
        trade.exit = price;
        trade.gross_bps = trade.side * (price / trade.entry - 1.0) * 10_000.0;
        trade.how = how;
        held.lived
    };
    for t in from..to.saturating_sub(1) {
        let m = &minutes[t];
        let read = from + (t - from + shift) % (to - from);
        let next = minutes[t + 1].open;
        let Some(mut held) = open.take() else {
            if let Some(b) = chosen(board, t, read, keys) {
                let channel = board.channels[t][b.index];
                let edge = |side: f64| m.close * channel.edge(side, 0).exp();
                let span = RANGES[b.index] / 2;
                let wide = keys.room * b.usual / 10_000.0;
                open = Some(Open {
                    target: edge(b.side),
                    stop: if b.side > 0.0 {
                        edge(-1.0).min(m.close * (1.0 - wide))
                    } else {
                        edge(1.0).max(m.close * (1.0 + wide))
                    },
                    lived: Lived {
                        plans: Vec::new(),
                        trade: Trade {
                            side: b.side,
                            opened: t + 1,
                            closed: t + 1,
                            horizon: span,
                            expected_bps: b.value,
                            entry: next,
                            exit: next,
                            gross_bps: 0.0,
                            cost_bps: 2.0 * board.fee_bps,
                            how: "open",
                        },
                    },
                });
            }
            continue;
        };
        let (side, span) = (held.lived.trade.side, held.lived.trade.horizon);
        let age = t - held.lived.trade.opened + 1;
        if age > 1 {
            held.lived.trade.cost_bps += side * board.funding[t] * 10_000.0;
        }
        let (worst, top) = if side > 0.0 {
            (m.low, m.high)
        } else {
            (m.high, m.low)
        };
        if side * (worst - held.stop) <= 0.0 {
            let gapped = side * (m.open - held.stop) < 0.0;
            let price = if gapped { m.open } else { held.stop };
            out.push(finish(held, t, price, "stop"));
            continue;
        }
        if side * (top - held.target) >= 0.0 {
            let price = held.target;
            out.push(finish(held, t, price, "target"));
            continue;
        }
        if age >= span * keys.stretch {
            out.push(finish(held, t + 1, next, "time"));
            continue;
        }
        if let Some(doubt) = keys.doubt
            && age % (span / SCALE).max(1) == 0
            && let Some(said) = support(scaled, &board.channels[t], read, span, side)
        {
            held.lived.plans.push((t, span, said));
            if said <= -doubt {
                out.push(finish(held, t + 1, next, "turned"));
                continue;
            }
        }
        open = Some(held);
    }
    if let Some(held) = open {
        out.push(finish(held, to - 1, minutes[to - 1].close, "end"));
    }
    out
}

/// When the point of a bet opened at `t` was first reached, in planned
/// times, up to `limit` of them and whatever the price did before, and the
/// deepest move against it until then, in distances to the point.
#[must_use]
pub fn arrival(minutes: &[Minute], t: usize, bet: &Bet, limit: usize) -> (Option<f64>, f64) {
    let close = minutes[t].close;
    let point = close * (1.0 + bet.side * bet.reward / 10_000.0);
    let span = RANGES[bet.index] / 2;
    let mut against = 0.0f64;
    for (k, m) in minutes[t + 1..].iter().take(span * limit).enumerate() {
        let (worst, top) = if bet.side > 0.0 {
            (m.low, m.high)
        } else {
            (m.high, m.low)
        };
        if bet.side * (top - point) >= 0.0 {
            return (Some((k + 1) as f64 / span as f64), against);
        }
        let depth = bet.side * (close - worst) / (bet.side * (point - close)).max(1e-9);
        against = against.max(depth);
    }
    (None, against)
}

#[cfg(test)]
#[path = "patient_spec.rs"]
mod spec;
