//! A position that plans again every minute.
//!
//! Definition, with `v_h = side payoff_h u_h` the move in bps the curve
//! expects from now by horizon `h`:
//! - the best horizon is the one with the largest `(v_h - c) / h^power`,
//!   `c` the round trip when flat and 0 when open (what was paid is
//!   spent): `power` 1/2 weighs the risk of waiting, 1 the time itself, so
//!   less in less time can beat more in more;
//! - flat: opens at the next minute's open when the best horizon, over
//!   both sides, expects at least `enter` round trips;
//! - open: the stop first; then the curve is read again: the plan takes
//!   the new best horizon, longer or shorter, and the position closes when
//!   the best one expects `-patience` of its usual move or less. A fall
//!   inside the plan's width does not close it;
//! - the stop is as wide as the plan, `u_h` from the entry: `Entry` keeps
//!   the first width, `Follow` takes the width of each new plan, `Guard`
//!   hangs the width from the best price and never loosens;
//! - without `replan`, the control: the first plan runs its time;
//! - costs as `plan`: taker both ways and funding.
//!
//! Source: optimal stopping by the value of continuing (Peskir and
//! Shiryaev (2006), "Optimal Stopping and Free-Boundary Problems").
//! Hypothesis (operator, 2026-12-15). Validation as `curve`, and against
//! the same curves shifted in time.
use super::Minute;
use super::curve::{SPANS, chance, part};
use super::forecast::Forecast;
use super::plan::Trade;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    Entry,
    Follow,
    Guard,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveKeys {
    pub enter: f64,
    pub power: f64,
    pub stop: Stop,
    pub patience: f64,
    pub replan: bool,
}

/// One change of plan: the minute, the horizon, and the chance of its
/// usual move for the side before the one against.
pub type Replan = (usize, usize, f64);

/// A closed position with its plans.
#[derive(Clone, Debug, PartialEq)]
pub struct Lived {
    pub trade: Trade,
    pub plans: Vec<Replan>,
}

/// Where the market stands: prices, volatility, funding and curves.
pub struct Market<'a> {
    pub minutes: &'a [Minute],
    pub volatility: &'a [f64],
    pub funding: &'a [f64],
    pub curves: &'a Forecast,
    /// Minutes the curves are read late, wrapping inside the run; zero
    /// but for the chance control.
    pub shift: usize,
    pub fee_bps: f64,
}

/// The best horizon for `side`: its index and the move expected, bps.
fn best(cell: &[f32], s: f64, side: f64, cost: f64, power: f64) -> (usize, f64) {
    let value = |i: usize| side * part(cell, i, 2) * s * (SPANS[i] as f64).sqrt() * 10_000.0;
    let rate = |i: usize| (value(i) - cost) / (SPANS[i] as f64).powf(power);
    let i = (0..SPANS.len())
        .max_by(|a, b| rate(*a).total_cmp(&rate(*b)))
        .unwrap_or(0);
    (i, value(i))
}

struct Open {
    lived: Lived,
    stop: f64,
    peak: f64,
}

/// Runs `from..to`. With `entries` (minute and side, in order) the curve
/// only manages what they open.
#[must_use]
pub fn live(
    market: &Market<'_>,
    (from, to): (usize, usize),
    keys: LiveKeys,
    entries: Option<&[(usize, f64)]>,
) -> Vec<Lived> {
    let minutes = market.minutes;
    let round = 2.0 * market.fee_bps;
    let from = from.max(market.curves.first);
    let to = to.min(minutes.len()).min(market.curves.end());
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    let mut given = entries.unwrap_or_default().iter().peekable();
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
        let read = from + (t - from + market.shift) % (to - from);
        let Some(cell) = market.curves.cell(read) else {
            continue;
        };
        let s = market.volatility[t];
        let next = minutes[t + 1].open;
        let usual = |i: usize| s * (SPANS[i] as f64).sqrt();
        if let Some(mut held) = open.take() {
            let side = held.lived.trade.side;
            if t > held.lived.trade.opened {
                held.lived.trade.cost_bps += side * market.funding[t] * 10_000.0;
            }
            let worst = if side > 0.0 { m.low } else { m.high };
            if side * (worst - held.stop) <= 0.0 {
                let gapped = side * (m.open - held.stop) < 0.0;
                let price = if gapped { m.open } else { held.stop };
                out.push(finish(held, t, price, "stop"));
                continue;
            }
            if !keys.replan {
                if t + 1 >= held.lived.trade.opened + held.lived.trade.horizon {
                    out.push(finish(held, t + 1, next, "time"));
                } else {
                    open = Some(held);
                }
                continue;
            }
            let (i, value) = best(cell, s, side, 0.0, keys.power);
            if value <= -keys.patience * usual(i) * 10_000.0 {
                out.push(finish(held, t + 1, next, "turned"));
                continue;
            }
            let high = if side > 0.0 { m.high } else { m.low };
            if side * (high - held.peak) > 0.0 {
                held.peak = high;
            }
            let entry = held.lived.trade.entry;
            match keys.stop {
                Stop::Entry => {}
                Stop::Follow => held.stop = entry * (1.0 - side * usual(i)),
                Stop::Guard => {
                    let stop = held.peak * (1.0 - side * usual(i));
                    if side * (stop - held.stop) > 0.0 {
                        held.stop = stop;
                    }
                }
            }
            if held.lived.plans.last().is_none_or(|p| p.1 != SPANS[i]) {
                let chance = chance(market.curves, read, i, side);
                held.lived.plans.push((t, SPANS[i], chance));
            }
            open = Some(held);
            continue;
        }
        let side = if entries.is_some() {
            while given.next_if(|(at, _)| *at < t).is_some() {}
            given.next_if(|(at, _)| *at == t).map(|(_, side)| *side)
        } else {
            let rated = |side: f64| best(cell, s, side, round, keys.power);
            let (up, down) = (rated(1.0), rated(-1.0));
            let side = if up.1 >= down.1 { 1.0 } else { -1.0 };
            (up.1.max(down.1) >= keys.enter * round).then_some(side)
        };
        let Some(side) = side else {
            continue;
        };
        let (i, value) = best(cell, s, side, round, keys.power);
        let chance = chance(market.curves, read, i, side);
        open = Some(Open {
            stop: next * (1.0 - side * usual(i)),
            peak: next,
            lived: Lived {
                plans: vec![(t, SPANS[i], chance)],
                trade: Trade {
                    side,
                    opened: t + 1,
                    closed: t + 1,
                    horizon: SPANS[i],
                    expected_bps: value,
                    entry: next,
                    exit: next,
                    gross_bps: 0.0,
                    cost_bps: round,
                    how: "open",
                },
            },
        });
    }
    if let Some(held) = open {
        out.push(finish(held, to - 1, minutes[to - 1].close, "end"));
    }
    out
}

#[cfg(test)]
#[path = "live_spec.rs"]
mod spec;
