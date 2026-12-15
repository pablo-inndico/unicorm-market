//! The channel of each range, and the bet it draws.
//!
//! Definition, for a range of `w` minutes: the least-squares line of the
//! last `w` log closes, with `sd` the root mean square of its residuals;
//! the channel is the line `WIDTH` deviations up and down, and goes on
//! with its slope. A long bets on the upper edge with the lower one as
//! its stop, a short the reverse, for `w / 2` minutes. `payoff` is the
//! log move at the first edge reached (the stop when one minute reaches
//! both), or at the end of the time, over the usual move
//! `u = s sqrt(w / 2)`, clamped to 4. A bet exists while the price is
//! inside `INSIDE` of the half width: outside there is no edge to aim at.
//! Readings added to `windows`, per range: place in the channel, slope
//! `b w / (s sqrt(w))`, width `sd / (s sqrt(w))`, and place by slope.
//!
//! Sources: regression channels (Raff (1991), "Trading the Regression
//! Channel", TASC 9(10)); pattern edges (Lo, Mamaysky and Wang (2000),
//! Journal of Finance 55(4)); barriers as `curve`. Hypothesis (operator,
//! 2026-12-15): the channels of several ranges state which time gives the
//! best reward for its risk. Validation: net result on a year the fit and
//! the keys did not see.
use super::Minute;
use super::forecast::{Forecast, walk_on};
use super::windows::Table;

/// Minutes of each channel; its bet lasts half of it.
pub const RANGES: [usize; 8] = [20, 60, 120, 240, 480, 960, 1_440, 2_880];
pub const WIDTH: f64 = 2.0;
pub const INSIDE: f64 = 0.95;
/// Targets per range: long reaches its edge, long payoff, and the short's.
pub const PARTS: usize = 4;
const READS: usize = 4;

/// A channel at one minute, in log price relative to its close.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Channel {
    pub center: f32,
    pub slope: f32,
    pub sd: f32,
}

impl Channel {
    /// The edge towards `side`, `ahead` minutes later.
    #[must_use]
    pub fn edge(&self, side: f64, ahead: usize) -> f64 {
        f64::from(self.center)
            + side * WIDTH * f64::from(self.sd)
            + f64::from(self.slope) * ahead as f64
    }

    /// Where the price is: -1 on the lower edge, 1 on the upper.
    #[must_use]
    pub fn place(&self) -> f64 {
        let half = WIDTH * f64::from(self.sd);
        if half > 1e-7 {
            -f64::from(self.center) / half
        } else {
            f64::INFINITY
        }
    }

    #[must_use]
    pub fn holds(&self) -> bool {
        self.place().abs() < INSIDE
    }
}

/// The channels of every minute, one per range; zero before its range.
#[must_use]
pub fn channels(minutes: &[Minute]) -> Vec<[Channel; RANGES.len()]> {
    // Sums from a fixed origin, reset by differences of prefix sums.
    let base = minutes.first().map_or(0.0, |m| m.close.ln());
    let (mut y, mut ty, mut yy) = (vec![0.0], vec![0.0], vec![0.0]);
    for (t, m) in minutes.iter().enumerate() {
        let v = m.close.ln() - base;
        y.push(y[t] + v);
        ty.push(ty[t] + t as f64 * v);
        yy.push(yy[t] + v * v);
    }
    (0..minutes.len())
        .map(|t| {
            let close = minutes[t].close.ln() - base;
            RANGES.map(|w| {
                if t + 1 < w {
                    return Channel::default();
                }
                let from = t + 1 - w;
                let n = w as f64;
                let mean = (y[t + 1] - y[from]) / n;
                let middle = from as f64 + (n - 1.0) / 2.0;
                let xx = n * (n * n - 1.0) / 12.0;
                let slope = (ty[t + 1] - ty[from] - middle * n * mean) / xx;
                let var = (yy[t + 1] - yy[from]) / n - mean * mean - slope * slope * xx / n;
                Channel {
                    center: (mean + slope * (n - 1.0) / 2.0 - close) as f32,
                    slope: slope as f32,
                    sd: var.max(0.0).sqrt() as f32,
                }
            })
        })
        .collect()
}

/// `table` with the readings of the channels after its own.
#[must_use]
pub fn extend(table: &Table, channels: &[[Channel; RANGES.len()]]) -> Table {
    let width = table.width + RANGES.len() * READS;
    let mut cells = Vec::with_capacity(channels.len() * width);
    for (t, at) in channels.iter().enumerate() {
        cells.extend_from_slice(table.row(t));
        for (c, w) in at.iter().zip(RANGES) {
            let unit = table.volatility[t] * (w as f64).sqrt();
            let place = if c.sd > 0.0 {
                c.place().clamp(-2.0, 2.0)
            } else {
                0.0
            };
            let slope = (f64::from(c.slope) * w as f64 / unit).clamp(-6.0, 6.0);
            let wide = (f64::from(c.sd) / unit).min(4.0);
            cells.extend([place, slope, wide, place * slope].map(|v| v as f32));
        }
    }
    Table {
        width,
        cells,
        volatility: table.volatility.clone(),
    }
}

/// What each bet drawn at `t` paid; `None` near the end.
#[must_use]
pub fn outcome(
    minutes: &[Minute],
    volatility: &[f64],
    channels: &[[Channel; RANGES.len()]],
    t: usize,
) -> Option<Vec<f64>> {
    if t + RANGES[RANGES.len() - 1] / 2 >= minutes.len() {
        return None;
    }
    let close = minutes[t].close;
    let mut out = Vec::with_capacity(RANGES.len() * PARTS);
    for (c, w) in channels[t].iter().zip(RANGES) {
        if !c.holds() {
            out.extend([0.0; PARTS]);
            continue;
        }
        let span = w / 2;
        let usual = volatility[t] * (span as f64).sqrt();
        let pay = |log: f64| (log / usual).clamp(-4.0, 4.0);
        let mut read = None;
        for k in 1..=span {
            let m = &minutes[t + k];
            let (up, down) = (c.edge(1.0, k), c.edge(-1.0, k));
            let (top, bottom) = (close * up.exp(), close * down.exp());
            read = match (m.high >= top, m.low <= bottom) {
                (true, true) => Some([0.0, pay(down), 0.0, -pay(up)]),
                (true, false) => Some([1.0, pay(up), 0.0, -pay(up)]),
                (false, true) => Some([0.0, pay(down), 1.0, -pay(down)]),
                (false, false) => continue,
            };
            break;
        }
        out.extend(read.unwrap_or_else(|| {
            let end = pay((minutes[t + span].close / close).ln());
            [0.0, end, 0.0, -end]
        }));
    }
    Some(out)
}

/// The stated result of every bet, after `months_before` months.
#[must_use]
pub fn bets(
    minutes: &[Minute],
    table: &Table,
    channels: &[[Channel; RANGES.len()]],
    months_before: usize,
) -> Forecast {
    walk_on(
        table,
        months_before,
        RANGES.len() * PARTS,
        RANGES[RANGES.len() - 1] / 2,
        &|t| outcome(minutes, &table.volatility, channels, t),
    )
}

/// What is stated at minute `t` for `side` on range `index`: the chance of
/// its edge before its stop, and the payoff. The mean of both sides stands
/// for each, so no side is favoured by the drift.
#[must_use]
pub fn stated(bets: &Forecast, t: usize, index: usize, side: f64) -> Option<(f64, f64)> {
    let (cell, level) = (bets.cell(t)?, bets.level(t)?);
    let k = index * PARTS;
    let own = k + if side > 0.0 { 0 } else { 2 };
    let even = |part: usize| (level[k + part] + level[k + 2 + part]) / 2.0;
    Some((
        even(0) + f64::from(cell[own]),
        even(1) + f64::from(cell[own + 1]),
    ))
}

#[cfg(test)]
#[path = "channel_spec.rs"]
mod spec;
