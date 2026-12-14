//! Ridge regression by its normal equations, solved by Gaussian
//! elimination with partial pivoting; features standardised on the rows
//! it is fitted on.

/// A fitted model.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub mean: Vec<f64>,
    pub scale: Vec<f64>,
    pub beta: Vec<f64>,
    pub intercept: f64,
    pub lambda: f64,
}

fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let factor = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}

impl Model {
    /// The model of `x` (rows of features) on `y` with penalty `lambda`.
    #[must_use]
    pub fn fit(x: &[Vec<f64>], y: &[f64], lambda: f64) -> Option<Self> {
        let (n, p) = (x.len(), x.first()?.len());
        let mean: Vec<f64> = (0..p)
            .map(|j| x.iter().map(|r| r[j]).sum::<f64>() / n as f64)
            .collect();
        let scale: Vec<f64> = (0..p)
            .map(|j| {
                let var = x.iter().map(|r| (r[j] - mean[j]).powi(2)).sum::<f64>() / n as f64;
                if var > 0.0 { var.sqrt() } else { 1.0 }
            })
            .collect();
        let z: Vec<Vec<f64>> = x
            .iter()
            .map(|r| (0..p).map(|j| (r[j] - mean[j]) / scale[j]).collect())
            .collect();
        let y_mean = y.iter().sum::<f64>() / n as f64;
        let mut a = vec![vec![0.0; p]; p];
        let mut b = vec![0.0; p];
        for (row, target) in z.iter().zip(y) {
            for i in 0..p {
                b[i] += row[i] * (target - y_mean);
                for j in 0..p {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
        for (i, line) in a.iter_mut().enumerate() {
            line[i] += lambda;
        }
        Some(Self {
            beta: solve(a, b)?,
            mean,
            scale,
            intercept: y_mean,
            lambda,
        })
    }

    /// The prediction for one row of features.
    #[must_use]
    pub fn predict(&self, row: &[f64]) -> f64 {
        self.intercept
            + row
                .iter()
                .enumerate()
                .map(|(j, v)| (v - self.mean[j]) / self.scale[j] * self.beta[j])
                .sum::<f64>()
    }
}

#[cfg(test)]
mod spec {
    use super::Model;

    #[test]
    fn it_recovers_a_linear_rule_and_shrinks_with_lambda() {
        let x: Vec<Vec<f64>> = (0..200)
            .map(|i| vec![(i % 17) as f64, (i % 5) as f64])
            .collect();
        let y: Vec<f64> = x.iter().map(|r| 2.0 * r[0] - 3.0 * r[1] + 1.0).collect();
        let model = Model::fit(&x, &y, 0.0).unwrap();
        assert!((model.predict(&[4.0, 2.0]) - 3.0).abs() < 1e-6);
        let shrunk = Model::fit(&x, &y, 1e6).unwrap();
        assert!(shrunk.beta.iter().all(|b| b.abs() < 0.1));
    }
}
