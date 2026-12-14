//! One shared ridge1 numerical kernel. Conditioning is mathematical, not unit conversion.
use v2_analysis_contracts::{FeatureScalar, InputReason, ModelCoefficient};
use v2_runtime_core::BasisPoints;
#[derive(Clone, Copy, Debug)]
pub struct LinearSample {
    pub features: [FeatureScalar; 6],
    pub outcome_bps: BasisPoints,
}
#[derive(Clone, Copy, Debug)]
pub struct NativeLinearFit {
    pub intercept_bps: BasisPoints,
    pub coefficients: [ModelCoefficient; 6],
}
impl NativeLinearFit {
    pub fn center(&self, x: [FeatureScalar; 6]) -> Result<BasisPoints, InputReason> {
        ordered_native_center(self.intercept_bps, &self.coefficients, &x)
    }
}
pub(crate) fn ordered_native_center(
    intercept: BasisPoints,
    beta: &[ModelCoefficient],
    x: &[FeatureScalar],
) -> Result<BasisPoints, InputReason> {
    if beta.len() != x.len() {
        return Err(InputReason::WrongDefinition);
    }
    let mut center = intercept;
    for (&b, &v) in beta.iter().zip(x) {
        let term = b * v;
        let next = center + term;
        if !term.is_finite() || !next.is_finite() {
            return Err(InputReason::NonFinite);
        }
        center = next;
    }
    if center.is_finite() {
        Ok(center)
    } else {
        Err(InputReason::NonFinite)
    }
}
pub fn fit_native_linear(
    rows: &[LinearSample],
    mask: [bool; 6],
) -> Result<NativeLinearFit, InputReason> {
    if rows.is_empty()
        || rows.len() > 4096
        || rows.iter().any(|r| {
            r.features
                .iter()
                .chain([&r.outcome_bps])
                .any(|x| !x.is_finite())
        })
    {
        return Err(InputReason::OutOfRange);
    }
    let n = rows.len() as f64;
    let mut mean = [0.; 6];
    let mut y_mean = 0.;
    for sample in rows {
        for (j, m) in mean.iter_mut().enumerate() {
            *m += sample.features[j] / n;
        }
        y_mean += sample.outcome_bps / n;
    }
    let mut scale = [0.; 6];
    for sample in rows {
        for (j, v) in scale.iter_mut().enumerate() {
            let d = sample.features[j] - mean[j];
            *v += d * d / n;
        }
    }
    for v in &mut scale {
        *v = if *v == 0. { 1. } else { v.sqrt() };
    }
    if mean
        .into_iter()
        .chain(scale)
        .chain([y_mean])
        .any(|x| !x.is_finite())
    {
        return Err(InputReason::NonFinite);
    }
    let mut a = [[0.; 7]; 6];
    for sample in rows {
        let mut z = [0.; 6];
        for j in 0..6 {
            if mask[j] {
                z[j] = (sample.features[j] - mean[j]) / scale[j];
            }
        }
        let y = sample.outcome_bps - y_mean;
        for j in 0..6 {
            for k in 0..6 {
                a[j][k] += z[j] * z[k] / n;
            }
            a[j][6] += z[j] * y / n;
        }
    }
    for (j, row) in a.iter_mut().enumerate() {
        row[j] += 1.;
    }
    // Partial pivoting on a fixed six-column system. Removed columns have zero RHS.
    for j in 0..6 {
        let pivot = (j..6)
            .max_by(|&a_row, &b_row| a[a_row][j].abs().total_cmp(&a[b_row][j].abs()))
            .ok_or(InputReason::InvalidRange)?;
        a.swap(j, pivot);
        let d = a[j][j];
        if !d.is_finite() || d.abs() < 1e-12 {
            return Err(InputReason::InvalidRange);
        }
        for k in j..7 {
            a[j][k] /= d;
        }
        for r in 0..6 {
            if r == j {
                continue;
            }
            let factor = a[r][j];
            for k in j..7 {
                a[r][k] -= factor * a[j][k];
            }
        }
    }
    let coefficients = std::array::from_fn(|j| a[j][6] / scale[j]);
    let intercept = y_mean
        - coefficients
            .iter()
            .zip(mean)
            .map(|(b, m)| b * m)
            .sum::<f64>();
    if coefficients
        .into_iter()
        .chain([intercept])
        .any(|x| !x.is_finite())
    {
        return Err(InputReason::NonFinite);
    }
    Ok(NativeLinearFit {
        intercept_bps: intercept,
        coefficients,
    })
}
