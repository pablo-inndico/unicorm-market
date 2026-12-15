//! The curve of one instant: for each horizon, the chance that the price
//! makes a usual move up before one down, and the reverse.
//!
//! Definition, with `u_h = s sqrt(h)` the usual move over `h` minutes
//! (`windows`), from the close `C`: `up_h` is 1 when a high reaches
//! `C exp(u_h)` before any low reaches `C exp(-u_h)`, within `h`;
//! `down_h` the reverse (a minute reaching both counts for neither);
//! `payoff_h` is 1, -1, or the final log move over `u_h` when neither is
//! reached. Each has its ridge model (`forecast::walk_on`), fitted on
//! earlier months only. A chance is the training mean less its side bias
//! `(up + down) / 2`, plus the model: no side is favoured by the drift.
//!
//! Source: the triple barrier (Lopez de Prado (2018), "Advances in
//! Financial Machine Learning", ch. 3); linear probability model.
//! Validation: stated against observed chance on months not seen.
use super::Minute;
use super::forecast::{Forecast, walk_on};
use super::windows::Table;

/// Horizons of the curve, minutes.
pub const SPANS: [usize; 11] = [10, 20, 30, 60, 120, 240, 300, 360, 480, 600, 1_440];
/// Readings per horizon: up, down, payoff.
pub const PARTS: usize = 3;

/// What happened from `t` at every horizon; `None` near the end.
#[must_use]
pub fn outcome(minutes: &[Minute], volatility: &[f64], t: usize) -> Option<Vec<f64>> {
    let longest = SPANS[SPANS.len() - 1];
    if t + longest >= minutes.len() {
        return None;
    }
    let from = minutes[t].close.ln();
    let mut out = Vec::with_capacity(SPANS.len() * PARTS);
    // The running extremes serve every width, smallest horizon first.
    for h in SPANS {
        let usual = volatility[t] * (h as f64).sqrt();
        let (top, bottom) = ((from + usual).exp(), (from - usual).exp());
        let mut read = None;
        for m in &minutes[t + 1..=t + h] {
            match (m.high >= top, m.low <= bottom) {
                (true, false) => read = Some([1.0, 0.0, 1.0]),
                (false, true) => read = Some([0.0, 1.0, -1.0]),
                (true, true) => read = Some([0.0, 0.0, 0.0]),
                _ => continue,
            }
            break;
        }
        out.extend(read.unwrap_or_else(|| {
            let end = (minutes[t + h].close.ln() - from) / usual;
            [0.0, 0.0, end.clamp(-1.0, 1.0)]
        }));
    }
    Some(out)
}

/// The curves of every minute after `months_before` months.
#[must_use]
pub fn curves(minutes: &[Minute], table: &Table, months_before: usize) -> Forecast {
    walk_on(
        table,
        months_before,
        SPANS.len() * PARTS,
        SPANS[SPANS.len() - 1],
        &|t| outcome(minutes, &table.volatility, t),
    )
}

/// The part `part` (0 up, 1 down, 2 payoff) of horizon `index`.
#[must_use]
pub fn part(cell: &[f32], index: usize, part: usize) -> f64 {
    f64::from(cell[index * PARTS + part])
}

/// The chance, 0 to 1, that the usual move of horizon `index` for `side`
/// comes before the one against it, as read at minute `t`.
#[must_use]
pub fn chance(curves: &Forecast, t: usize, index: usize, side: f64) -> f64 {
    let Some(cell) = curves.cell(t) else {
        return 0.0;
    };
    let level = curves
        .level(t)
        .map_or(0.0, |l| (l[index * PARTS] + l[index * PARTS + 1]) / 2.0);
    level + part(cell, index, usize::from(side < 0.0))
}
