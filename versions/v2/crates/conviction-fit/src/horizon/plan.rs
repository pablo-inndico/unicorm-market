//! The active position: each entry states its side, its horizon, its
//! target and its stop, and every closed minute reads all windows again.
//!
//! Definition, with `f_h` the forecast in bps at horizon `h` and
//! `u_h = 10^4 s sqrt(h)` the usual move over it:
//! - the plan of a minute is the horizon with the largest
//!   `(|f_h| - R) / u_h` among those with `|f_h| >= enter * R`, `R` the
//!   round trip in bps; its side is the sign of `f_h`;
//! - flat: a plan opens at the next minute's open, with target
//!   `target * u_h` and stop `stop * u_h` from the entry when set;
//! - open: the stop, then the target, if the minute touched them (a
//!   minute touching both is a stop, and a stop that gaps pays the open);
//!   then the idea is void when the forecast for the time left leans
//!   against it by at least `void` bps; then, once the time is spent, the
//!   plan of the minute renews it if it has the same side, else it closes;
//! - costs: the taker fee on each side and the funding of each settlement
//!   the position is open through (long pays a positive rate).
//!
//! Source: triple barrier with a vertical barrier set by the forecast
//! (Lopez de Prado (2018), "Advances in Financial Machine Learning",
//! ch. 3). Validation: the keys chosen on the first months and judged on
//! the last ones.
use super::forecast::Forecast;
use super::{HORIZONS, Minute};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    pub enter: f64,
    pub target: Option<f64>,
    pub stop: Option<f64>,
    pub void: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trade {
    pub side: f64,
    pub opened: usize,
    pub closed: usize,
    /// Minutes the plan gave itself at the open, and the move it expected.
    pub horizon: usize,
    pub expected_bps: f64,
    pub entry: f64,
    pub exit: f64,
    pub gross_bps: f64,
    pub cost_bps: f64,
    pub how: &'static str,
}

impl Trade {
    #[must_use]
    pub fn net_bps(&self) -> f64 {
        self.gross_bps - self.cost_bps
    }
}

struct Open {
    trade: Trade,
    due: usize,
    target: Option<f64>,
    stop: Option<f64>,
}

fn plan(cell: &[f32], volatility: f64, enter: f64, round: f64) -> Option<(usize, f64)> {
    HORIZONS
        .iter()
        .zip(cell)
        .map(|(h, f)| {
            let usual = volatility * (*h as f64).sqrt() * 10_000.0;
            (*h, f64::from(*f) * usual, usual)
        })
        .filter(|(_, f, _)| f.abs() >= enter * round)
        .max_by(|a, b| ((a.1.abs() - round) / a.2).total_cmp(&((b.1.abs() - round) / b.2)))
        .map(|(h, f, _)| (h, f))
}

/// Runs the active position over `from..to`. `funding` is the rate
/// settled at the open of each minute, zero elsewhere.
#[must_use]
pub fn run(
    minutes: &[Minute],
    volatility: &[f64],
    funding: &[f64],
    forecast: &Forecast,
    (from, to): (usize, usize),
    keys: Keys,
    fee_bps: f64,
) -> Vec<Trade> {
    let round = 2.0 * fee_bps;
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    let to = to
        .min(minutes.len())
        .min(forecast.first + forecast.cells.len());
    for t in from.max(forecast.first)..to.saturating_sub(1) {
        let m = &minutes[t];
        let Some(cell) = forecast.cell(t) else {
            continue;
        };
        let next = minutes[t + 1].open;
        let mut close: Option<(usize, f64, &'static str)> = None;
        if let Some(held) = open.as_mut() {
            let side = held.trade.side;
            if t > held.trade.opened {
                held.trade.cost_bps += side * funding[t] * 10_000.0;
            }
            let worst = if side > 0.0 { m.low } else { m.high };
            let best = if side > 0.0 { m.high } else { m.low };
            let left = held.due.saturating_sub(t);
            if let Some(stop) = held.stop.filter(|s| side * (worst - s) <= 0.0) {
                let price = if side * (m.open - stop) < 0.0 {
                    m.open
                } else {
                    stop
                };
                close = Some((t, price, "stop"));
            } else if let Some(target) = held.target.filter(|p| side * (best - p) >= 0.0) {
                close = Some((t, target, "target"));
            } else {
                let index = HORIZONS.iter().position(|h| *h >= left).unwrap_or(0);
                let usual = volatility[t] * (HORIZONS[index] as f64).sqrt() * 10_000.0;
                let lean = side * f64::from(cell[index]) * usual;
                if keys.void.is_some_and(|v| lean <= -v) {
                    close = Some((t + 1, next, "void"));
                } else if left == 0 {
                    match plan(cell, volatility[t], keys.enter, round) {
                        Some((h, f)) if f * side > 0.0 => held.due = t + h,
                        _ => close = Some((t + 1, next, "time")),
                    }
                }
            }
        }
        if let Some((at, price, how)) = close {
            if let Some(mut held) = open.take() {
                held.trade.closed = at;
                held.trade.exit = price;
                held.trade.gross_bps =
                    held.trade.side * (price / held.trade.entry - 1.0) * 10_000.0;
                held.trade.how = how;
                out.push(held.trade);
            }
            continue;
        }
        if open.is_none()
            && let Some((h, f)) = plan(cell, volatility[t], keys.enter, round)
        {
            let usual = volatility[t] * (h as f64).sqrt();
            let side = f.signum();
            open = Some(Open {
                trade: Trade {
                    side,
                    opened: t + 1,
                    closed: t + 1,
                    horizon: h,
                    expected_bps: f.abs(),
                    entry: next,
                    exit: next,
                    gross_bps: 0.0,
                    cost_bps: round,
                    how: "open",
                },
                due: t + 1 + h,
                target: keys.target.map(|q| next * (1.0 + side * q * usual)),
                stop: keys.stop.map(|q| next * (1.0 - side * q * usual)),
            });
        }
    }
    if let Some(mut held) = open {
        let last = &minutes[to - 1];
        held.trade.closed = to - 1;
        held.trade.exit = last.close;
        held.trade.gross_bps = held.trade.side * (last.close / held.trade.entry - 1.0) * 10_000.0;
        held.trade.how = "end";
        out.push(held.trade);
    }
    out
}

#[cfg(test)]
#[path = "plan_spec.rs"]
mod spec;
