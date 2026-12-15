//! The operator's rule, without a fit: the long windows decide the side,
//! the short ones the moment.
//!
//! Definition, at a closed minute:
//! - the side is the sign of the trend over the windows of `LONG`
//!   minutes or more, when a share `agree` of them has that sign;
//! - `absorbed`: the last ten minutes went against the side and the last
//!   two came back to it, the bounce being taken back;
//! - `room`: the price is not already at the far edge of its day, its
//!   `place` in 24 hours at most `EDGE` towards the side;
//! - the plan aims `horizon` minutes ahead.
//!
//! Source: time-series momentum with a pullback entry, see `windows`.
//! Hypothesis and validation as `horizon`: the keys chosen on the first
//! months and judged on the last ones, against the same entries with a
//! random side.
use super::forecast::Forecast;
use super::windows::{COUNT, Table, WARM};
use super::{HORIZONS, WINDOWS};

pub const LONG: usize = 60;
pub const EDGE: f32 = 0.8;
/// Passes any `enter` in `plan`: the rule does not state a size.
const SURE: f32 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub agree: f64,
    pub absorbed: bool,
    pub room: bool,
    pub horizon: usize,
}

fn trend(row: &[f32], window: usize) -> f32 {
    WINDOWS
        .iter()
        .position(|w| *w == window)
        .map_or(0.0, |i| row[i * 5])
}

impl Rule {
    /// The side at one minute's readings, zero for none.
    #[must_use]
    pub fn side(&self, row: &[f32]) -> f32 {
        debug_assert_eq!(row.len(), COUNT);
        let long: Vec<f32> = WINDOWS
            .iter()
            .enumerate()
            .filter(|(_, w)| **w >= LONG)
            .map(|(i, _)| row[i * 5])
            .collect();
        let up = long.iter().filter(|t| **t > 0.0).count() as f64 / long.len() as f64;
        let side = if up >= self.agree {
            1.0
        } else if 1.0 - up >= self.agree {
            -1.0
        } else {
            return 0.0;
        };
        if self.absorbed && !(side * trend(row, 10) < 0.0 && side * trend(row, 2) > 0.0) {
            return 0.0;
        }
        let place = WINDOWS
            .iter()
            .position(|w| *w == 1_440)
            .map_or(0.0, |i| row[i * 5 + 1]);
        if self.room && side * place > EDGE {
            return 0.0;
        }
        side
    }

    /// The rule as a forecast, for `plan::run`.
    #[must_use]
    pub fn forecast(&self, table: &Table) -> Forecast {
        let index = HORIZONS
            .iter()
            .position(|h| *h == self.horizon)
            .unwrap_or(0);
        let cells = (WARM..table.volatility.len())
            .flat_map(|t| {
                let mut cell = [0.0; HORIZONS.len()];
                cell[index] = self.side(table.row(t)) * SURE;
                cell
            })
            .collect();
        Forecast {
            first: WARM,
            width: HORIZONS.len(),
            cells,
            lambdas: Vec::new(),
            levels: Vec::new(),
        }
    }
}

/// `forecast` with the side of every minute drawn at random.
#[must_use]
pub fn random_side(forecast: &Forecast, seed: u64) -> Forecast {
    let cells = forecast
        .cells
        .chunks(forecast.width)
        .enumerate()
        .flat_map(|(t, cell)| {
            // SplitMix64 of the seed and the minute.
            let mut x = seed
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(t as u64)
                .wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 30)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^= x >> 31;
            let sign = if x & 1 == 0 { 1.0 } else { -1.0 };
            cell.iter().map(move |f| f * sign)
        })
        .collect();
    Forecast {
        first: forecast.first,
        width: forecast.width,
        cells,
        lambdas: Vec::new(),
        levels: Vec::new(),
    }
}

#[cfg(test)]
mod spec {
    use super::{COUNT, Rule, WINDOWS};

    #[test]
    fn the_long_windows_decide_and_the_bounce_times() {
        let mut row = vec![0.0f32; COUNT];
        for (i, w) in WINDOWS.iter().enumerate() {
            row[i * 5] = if *w >= 60 { -1.0 } else { 0.5 };
        }
        let rule = |absorbed, room| Rule {
            agree: 1.0,
            absorbed,
            room,
            horizon: 60,
        };
        assert_eq!(rule(false, false).side(&row), -1.0);
        // The bounce still runs: the two-minute trend is up.
        assert_eq!(rule(true, false).side(&row), 0.0);
        row[5] = -0.5;
        assert_eq!(rule(true, false).side(&row), -1.0);
        let day = WINDOWS.iter().position(|w| *w == 1_440).unwrap();
        row[day * 5 + 1] = -0.95;
        assert_eq!(rule(true, true).side(&row), 0.0);
        row[day * 5] = 1.0;
        assert_eq!(rule(false, false).side(&row), 0.0);
    }
}
