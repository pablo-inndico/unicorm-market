//! Walk-forward folds: train on the days before `D`, choose `lambda` on
//! the last of them, test on `D`, against the equal-weight conviction.
use crate::ROUND_TRIP_BPS;
use crate::ridge::Model;
use crate::rows::Row;
use crate::score::{acted, spearman};

/// Penalties tried on the validation day.
pub const LAMBDAS: [f64; 5] = [0.1, 1.0, 10.0, 100.0, 1_000.0];
/// Share of the rows acted on, by `|signal|`.
pub const ACT_SHARE: f64 = 0.1;

/// One test day.
#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub day: i64,
    pub train_rows: usize,
    pub test_rows: usize,
    pub lambda: f64,
    pub fitted_rank: f64,
    pub equal_rank: f64,
    pub fitted_acted: (usize, f64),
    pub equal_acted: (usize, f64),
    pub model: Model,
}

impl Fold {
    /// The fitted model beats equal weights on this day, on both counts.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.fitted_rank > self.equal_rank && self.fitted_acted.1 > self.equal_acted.1
    }
}

fn split(rows: &[Row], keep: impl Fn(i64) -> bool) -> (Vec<Vec<f64>>, Vec<f64>, Vec<f64>) {
    let chosen: Vec<&Row> = rows.iter().filter(|r| keep(r.day)).collect();
    (
        chosen.iter().map(|r| r.features.clone()).collect(),
        chosen.iter().map(|r| r.target).collect(),
        chosen.iter().map(|r| r.equal).collect(),
    )
}

/// The folds of `rows` for each day with at least one earlier day; days
/// with fewer than `min_rows` rows are skipped as test days.
#[must_use]
pub fn folds(rows: &[Row], min_rows: usize) -> Vec<Fold> {
    let mut days: Vec<i64> = rows.iter().map(|r| r.day).collect();
    days.sort_unstable();
    days.dedup();
    let mut out = Vec::new();
    for (index, &day) in days.iter().enumerate().skip(1) {
        let (x_test, y_test, equal) = split(rows, |d| d == day);
        if y_test.len() < min_rows {
            continue;
        }
        let last = days[index - 1];
        let (x_fit, y_fit, _) = split(rows, |d| d < last);
        let (x_val, y_val, _) = split(rows, |d| d == last);
        let lambda = if x_fit.len() >= min_rows && y_val.len() >= min_rows {
            LAMBDAS
                .iter()
                .copied()
                .filter_map(|l| {
                    let m = Model::fit(&x_fit, &y_fit, l)?;
                    let p: Vec<f64> = x_val.iter().map(|r| m.predict(r)).collect();
                    Some((l, spearman(&p, &y_val)))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(100.0, |(l, _)| l)
        } else {
            100.0
        };
        let (x_train, y_train, _) = split(rows, |d| d < day);
        let Some(model) = Model::fit(&x_train, &y_train, lambda) else {
            continue;
        };
        let predicted: Vec<f64> = x_test.iter().map(|r| model.predict(r)).collect();
        out.push(Fold {
            day,
            train_rows: y_train.len(),
            test_rows: y_test.len(),
            lambda,
            fitted_rank: spearman(&predicted, &y_test),
            equal_rank: spearman(&equal, &y_test),
            fitted_acted: acted(&predicted, &y_test, ACT_SHARE, ROUND_TRIP_BPS),
            equal_acted: acted(&equal, &y_test, ACT_SHARE, ROUND_TRIP_BPS),
            model,
        });
    }
    out
}
