//! One ridge model per horizon, refitted each month on the past alone.
//!
//! Definition: the target at horizon `h` is
//! `ln(C_(t+h) / C_t) / (s_t sqrt(h))`, clamped to 4; the model is
//! `beta = (Z'Z + lambda n I)^-1 Z'y` on readings standardised with its
//! own training rows (Hoerl and Kennard (1970), Technometrics 12(1)). A
//! fold trains on every minute in `STRIDE` whose target is known before
//! the fold starts; `lambda` is the one with the best mean correlation on
//! the last training month, fitted without it. The forecast in bps is
//! `10^4 s_t sqrt(h) (beta z + mean)`, less the mean: no drift is bet on.
use super::windows::{Table, WARM};
use super::{HORIZONS, Minute};

pub const STRIDE: usize = 5;
pub const MONTH: usize = 43_200;
pub const LAMBDAS: [f64; 4] = [0.001, 0.01, 0.1, 1.0];

/// Running sums of the normal equations, so folds only add their rows.
#[derive(Clone)]
struct Sums {
    width: usize,
    n: f64,
    x: Vec<f64>,
    xx: Vec<f64>,
    xy: Vec<Vec<f64>>,
    y: Vec<f64>,
}

impl Sums {
    fn new(width: usize, targets: usize) -> Self {
        Self {
            width,
            n: 0.0,
            x: vec![0.0; width],
            xx: vec![0.0; width * width],
            xy: vec![vec![0.0; width]; targets],
            y: vec![0.0; targets],
        }
    }

    fn add(&mut self, row: &[f32], y: &[f64]) {
        let width = self.width;
        let row: Vec<f64> = row.iter().map(|v| f64::from(*v)).collect();
        self.n += 1.0;
        for (sum, target) in self.y.iter_mut().zip(y) {
            *sum += target;
        }
        for i in 0..width {
            self.x[i] += row[i];
            let line = &mut self.xx[i * width..(i + 1) * width];
            for j in i..width {
                line[j] += row[i] * row[j];
            }
            for (h, target) in y.iter().enumerate() {
                self.xy[h][i] += row[i] * target;
            }
        }
    }

    /// The models of every horizon; the mean target is left out.
    fn solve(&self, lambda: f64) -> Vec<Fitted> {
        let width = self.width;
        let mean: Vec<f64> = self.x.iter().map(|v| v / self.n).collect();
        let scale: Vec<f64> = (0..width)
            .map(|i| {
                let var = self.xx[i * width + i] / self.n - mean[i] * mean[i];
                if var > 1e-12 { var.sqrt() } else { 1.0 }
            })
            .collect();
        let mut a = vec![0.0; width * width];
        for i in 0..width {
            for j in i..width {
                let c =
                    (self.xx[i * width + j] / self.n - mean[i] * mean[j]) / (scale[i] * scale[j]);
                a[i * width + j] = c;
                a[j * width + i] = c;
            }
            a[i * width + i] += lambda;
        }
        let root = cholesky(&a, width);
        self.xy
            .iter()
            .zip(&self.y)
            .map(|(xy, y)| {
                let level = y / self.n;
                let b: Vec<f64> = (0..width)
                    .map(|i| (xy[i] / self.n - mean[i] * level) / scale[i])
                    .collect();
                Fitted {
                    level,
                    mean: mean.clone(),
                    beta: back(&root, b)
                        .iter()
                        .zip(&scale)
                        .map(|(b, s)| b / s)
                        .collect(),
                }
            })
            .collect()
    }
}

fn cholesky(a: &[f64], width: usize) -> Vec<f64> {
    let mut l = vec![0.0; width * width];
    for i in 0..width {
        for j in 0..=i {
            let sum: f64 = (0..j).map(|k| l[i * width + k] * l[j * width + k]).sum();
            l[i * width + j] = if i == j {
                (a[i * width + i] - sum).max(1e-12).sqrt()
            } else {
                (a[i * width + j] - sum) / l[j * width + j]
            };
        }
    }
    l
}

fn back(l: &[f64], mut b: Vec<f64>) -> Vec<f64> {
    let width = b.len();
    for i in 0..width {
        let sum: f64 = (0..i).map(|k| l[i * width + k] * b[k]).sum();
        b[i] = (b[i] - sum) / l[i * width + i];
    }
    for i in (0..width).rev() {
        let sum: f64 = (i + 1..width).map(|k| l[k * width + i] * b[k]).sum();
        b[i] = (b[i] - sum) / l[i * width + i];
    }
    b
}

/// One horizon's model, on raw readings.
#[derive(Clone)]
pub struct Fitted {
    /// The mean target of the training rows; `read` leaves it out.
    pub level: f64,
    mean: Vec<f64>,
    pub beta: Vec<f64>,
}

impl Fitted {
    fn read(&self, row: &[f32]) -> f64 {
        row.iter()
            .zip(&self.mean)
            .zip(&self.beta)
            .map(|((x, m), b)| (f64::from(*x) - m) * b)
            .sum()
    }
}

/// The forecasts of every minute from `first`, `width` per minute; for
/// `walk`, in units of `s sqrt(h)`, one per horizon.
pub struct Forecast {
    pub first: usize,
    pub width: usize,
    pub cells: Vec<f32>,
    pub lambdas: Vec<f64>,
    /// The mean targets of each month's training, left out of `cells`.
    pub levels: Vec<Vec<f64>>,
}

impl Forecast {
    /// The forecasts of minute `t`, if it has them.
    #[must_use]
    pub fn cell(&self, t: usize) -> Option<&[f32]> {
        let i = t.checked_sub(self.first)? * self.width;
        self.cells.get(i..i + self.width)
    }

    /// The mean targets behind minute `t`.
    #[must_use]
    pub fn level(&self, t: usize) -> Option<&[f64]> {
        let month = t.checked_sub(self.first)? / MONTH;
        self.levels.get(month).map(Vec::as_slice)
    }

    /// The minute after the last forecast.
    #[must_use]
    pub fn end(&self) -> usize {
        self.first + self.cells.len() / self.width.max(1)
    }
}

/// The target at `t`, or `None` when it is not known yet.
#[must_use]
pub fn target(minutes: &[Minute], volatility: &[f64], t: usize, h: usize) -> Option<f64> {
    let then = minutes.get(t + h)?;
    let move_ = (then.close / minutes[t].close).ln() / (volatility[t] * (h as f64).sqrt());
    Some(move_.clamp(-4.0, 4.0))
}

/// Pearson correlation.
#[must_use]
pub fn correlation(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len() as f64;
    let (mx, my) = (
        pairs.iter().map(|p| p.0).sum::<f64>() / n,
        pairs.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (x, y) in pairs {
        xy += (x - mx) * (y - my);
        xx += (x - mx).powi(2);
        yy += (y - my).powi(2);
    }
    xy / (xx * yy).sqrt().max(1e-12)
}

/// Walks the months after `months_before` of training.
#[must_use]
pub fn walk(minutes: &[Minute], table: &Table, months_before: usize) -> Forecast {
    let reads = |t: usize| -> Option<Vec<f64>> {
        HORIZONS
            .iter()
            .map(|h| target(minutes, &table.volatility, t, *h))
            .collect()
    };
    let longest = HORIZONS[HORIZONS.len() - 1];
    walk_on(table, months_before, HORIZONS.len(), longest, &reads)
}

/// Walks any `targets` per minute, as `reads` states them; they look at
/// most `longest` minutes ahead.
#[must_use]
pub fn walk_on(
    table: &Table,
    months_before: usize,
    targets: usize,
    longest: usize,
    reads: &dyn Fn(usize) -> Option<Vec<f64>>,
) -> Forecast {
    let minutes = table.volatility.len();
    let add = |sums: &mut Sums, from: usize, to: usize| {
        for t in (from..to).filter(|t| t % STRIDE == 0) {
            if let Some(y) = reads(t) {
                sums.add(table.row(t), &y);
            }
        }
    };
    let first = WARM + months_before * MONTH;
    let mut out = Forecast {
        first,
        width: targets,
        cells: Vec::new(),
        lambdas: Vec::new(),
        levels: Vec::new(),
    };
    // `early` stops a horizon before the last training month.
    let mut early = Sums::new(table.width, targets);
    let mut done = WARM;
    let mut start = first;
    while start < minutes {
        let cut = start - MONTH;
        add(&mut early, done, cut - longest);
        done = cut - longest;
        let known: Vec<(usize, Vec<f64>)> = (cut..start - longest)
            .filter(|t| t % STRIDE == 0)
            .filter_map(|t| Some((t, reads(t)?)))
            .collect();
        let score = |lambda: f64| -> f64 {
            early
                .solve(lambda)
                .iter()
                .enumerate()
                .map(|(k, model)| {
                    let pairs: Vec<(f64, f64)> = known
                        .iter()
                        .map(|(t, y)| (model.read(table.row(*t)), y[k]))
                        .collect();
                    correlation(&pairs)
                })
                .sum()
        };
        let lambda = LAMBDAS
            .into_iter()
            .map(|l| (score(l), l))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(1.0, |(_, l)| l);
        let mut late = early.clone();
        add(&mut late, done, start - longest);
        let models = late.solve(lambda);
        let end = (start + MONTH).min(minutes);
        for t in start..end {
            let row = table.row(t);
            out.cells.extend(models.iter().map(|m| m.read(row) as f32));
        }
        out.lambdas.push(lambda);
        out.levels.push(models.iter().map(|m| m.level).collect());
        start = end;
    }
    out
}

#[cfg(test)]
mod spec {
    use super::super::windows::COUNT;
    use super::Sums;

    #[test]
    fn a_fit_finds_the_weights_when_nothing_has_a_zero_mean() {
        let mut sums = Sums::new(COUNT, 1);
        let row = |t: usize| -> Vec<f32> {
            (0..COUNT)
                .map(|i| 3.0 + ((t * (i + 3) * 7_919) % 101) as f32 / 101.0)
                .collect()
        };
        let truth = |r: &[f32]| 5.0 + 0.5 * f64::from(r[0]) - 0.25 * f64::from(r[7]);
        for t in 0..20_000 {
            let r = row(t);
            sums.add(&r, &[truth(&r)]);
        }
        let model = &sums.solve(1e-6)[0];
        for t in 0..50 {
            let r = row(t);
            assert!((model.level + model.read(&r) - truth(&r)).abs() < 0.01);
        }
    }
}
