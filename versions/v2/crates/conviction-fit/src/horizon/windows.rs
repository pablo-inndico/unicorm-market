//! The readings of every window at each closed minute.
//!
//! Definition, at minute `t`, with `s` the one-minute volatility (root of
//! the exponential mean of squared log returns, `VOL_MIN` minutes), for a
//! window of `w` minutes:
//! - `trend = ln(C_t / C_(t-w)) / (s sqrt(w))`, clamped to 4;
//! - `place = 2 (C_t - low_w) / (high_w - low_w) - 1`: -1 on the floor of
//!   the window, 1 on its ceiling;
//! - `flow = sum(q (2 b - 1)) / sum(q)`, taker imbalance of quote volume;
//! - `ceiling = max(place, 0) max(flow, 0)`, buying into the ceiling, and
//!   `floor = max(-place, 0) max(-flow, 0)`, selling into the floor: the
//!   fit decides whether it is absorbed or breaks.
//!
//! Levels: for each decay of `LEVEL_MIN` minutes, the decayed volume
//! traded per 5 bps band; the reading is `(below - above) / (below +
//! above)` within `LEVEL_REACH` bands of the price.
//!
//! Sources: time-series momentum (Moskowitz, Ooi and Pedersen (2012), JFE
//! 104(2)); trading range and support/resistance (Brock, Lakonishok and
//! LeBaron (1992), Journal of Finance 47(5)); order flow (Evans and Lyons
//! (2002), JPE 110(1)). Hypothesis: windows of several lengths read
//! together say more of the next hours than the nearest one. Validation:
//! correlation and net result on months the fit did not see.
use std::collections::{HashMap, VecDeque};

use super::{Minute, WINDOWS};

pub const VOL_MIN: f64 = 240.0;
pub const LEVEL_MIN: [f64; 4] = [120.0, 480.0, 1_440.0, 4_320.0];
const LEVEL_REACH: i64 = 12;
const LOG_BAND: f64 = 0.000_5;
/// Readings per minute.
pub const COUNT: usize = WINDOWS.len() * 5 + LEVEL_MIN.len();
/// Minutes before the first reading.
pub const WARM: usize = 4_320;

/// The readings of every minute, `width` per minute, and the volatility.
pub struct Table {
    pub width: usize,
    pub cells: Vec<f32>,
    pub volatility: Vec<f64>,
}

impl Table {
    #[must_use]
    pub fn row(&self, t: usize) -> &[f32] {
        &self.cells[t * self.width..(t + 1) * self.width]
    }
}

/// The rolling extreme of a window, by a monotonic queue.
struct Extreme {
    window: usize,
    sign: f64,
    queue: VecDeque<(usize, f64)>,
}

impl Extreme {
    fn push(&mut self, t: usize, value: f64) -> f64 {
        let v = self.sign * value;
        while self.queue.back().is_some_and(|(_, last)| *last <= v) {
            self.queue.pop_back();
        }
        self.queue.push_back((t, v));
        while self
            .queue
            .front()
            .is_some_and(|(i, _)| i + self.window <= t)
        {
            self.queue.pop_front();
        }
        self.sign * self.queue.front().map_or(v, |(_, x)| *x)
    }
}

#[derive(Default)]
struct Level {
    bands: HashMap<i64, f64>,
    gain: f64,
}

impl Level {
    /// Adds `quote` at `band`, the past fading with constant `tau`.
    fn push(&mut self, band: i64, quote: f64, tau: f64) {
        if self.gain == 0.0 {
            self.gain = 1.0;
        }
        self.gain *= (1.0 / tau).exp();
        *self.bands.entry(band).or_default() += quote * self.gain;
        if self.gain > 1e12 {
            let gain = self.gain;
            self.bands.retain(|_, v| {
                *v /= gain;
                *v > 1.0
            });
            self.gain = 1.0;
        }
    }

    fn lean(&self, band: i64) -> f64 {
        let sum = |sign: i64| -> f64 {
            (1..=LEVEL_REACH)
                .filter_map(|k| self.bands.get(&(band + sign * k)))
                .sum()
        };
        let (below, above) = (sum(-1), sum(1));
        if below + above > 0.0 {
            (below - above) / (below + above)
        } else {
            0.0
        }
    }
}

/// Reads every minute of `minutes`; each row uses only that minute and
/// earlier ones.
#[must_use]
pub fn read(minutes: &[Minute]) -> Table {
    let n = minutes.len();
    let mut cells = vec![0.0f32; n * COUNT];
    let mut volatility = vec![0.0; n];
    let mut signed = vec![0.0; n + 1];
    let mut total = vec![0.0; n + 1];
    let mut tops: Vec<Extreme> = Vec::new();
    let mut lows: Vec<Extreme> = Vec::new();
    for window in WINDOWS {
        let extreme = |sign| Extreme {
            window,
            sign,
            queue: VecDeque::new(),
        };
        tops.push(extreme(1.0));
        lows.push(extreme(-1.0));
    }
    let mut levels: Vec<Level> = LEVEL_MIN.iter().map(|_| Level::default()).collect();
    let keep = (-1.0 / VOL_MIN).exp();
    let mut variance = 0.0;
    for (t, m) in minutes.iter().enumerate() {
        signed[t + 1] = signed[t] + m.quote * (2.0 * m.buy_share - 1.0);
        total[t + 1] = total[t] + m.quote;
        if t > 0 {
            let r = (m.close / minutes[t - 1].close).ln();
            variance = if t == 1 {
                r * r
            } else {
                keep * variance + (1.0 - keep) * r * r
            };
        }
        let s = variance.sqrt().max(1e-6);
        volatility[t] = s;
        let band = (m.close.ln() / LOG_BAND).floor() as i64;
        let row = &mut cells[t * COUNT..(t + 1) * COUNT];
        for (i, &w) in WINDOWS.iter().enumerate() {
            let high = tops[i].push(t, m.high);
            let low = lows[i].push(t, m.low);
            if t < w {
                continue;
            }
            let trend = (m.close / minutes[t - w].close).ln() / (s * (w as f64).sqrt());
            let place = if high > low {
                2.0 * (m.close - low) / (high - low) - 1.0
            } else {
                0.0
            };
            let traded = total[t + 1] - total[t + 1 - w];
            let flow = if traded > 0.0 {
                (signed[t + 1] - signed[t + 1 - w]) / traded
            } else {
                0.0
            };
            let read = [
                trend.clamp(-4.0, 4.0),
                place,
                flow,
                place.max(0.0) * flow.max(0.0),
                (-place).max(0.0) * (-flow).max(0.0),
            ];
            for (k, value) in read.into_iter().enumerate() {
                row[i * 5 + k] = value as f32;
            }
        }
        for (i, level) in levels.iter_mut().enumerate() {
            level.push(band, m.quote, LEVEL_MIN[i]);
            row[WINDOWS.len() * 5 + i] = level.lean(band) as f32;
        }
    }
    Table {
        width: COUNT,
        cells,
        volatility,
    }
}
