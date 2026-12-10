//! Fixed fit-only numerical conditioning, ridge1, unpenalized intercept, no search.
use super::*;
pub(super) struct NativeFit {
    pub intercept: v2_runtime_core::BasisPoints,
    pub coefficients: [ModelCoefficient; 6],
}
impl NativeFit {
    pub fn center(&self, x: [Option<f64>; 6]) -> Result<f64, InputReason> {
        let mut value = self.intercept;
        for (b, x) in self.coefficients.iter().zip(x) {
            value += b * x.ok_or(InputReason::MissingInput)?;
        }
        if value.is_finite() {
            Ok(value)
        } else {
            Err(InputReason::NonFinite)
        }
    }
}
pub(super) fn fit(
    s: &StatisticalStudy,
    rows: &[usize],
    variant: StudyVariant,
) -> Result<NativeFit, InputReason> {
    if variant == StudyVariant::B0 {
        return Ok(NativeFit {
            intercept: 0.,
            coefficients: [0.; 6],
        });
    }
    let samples = rows
        .iter()
        .map(|&i| {
            let mut features = [0.; 6];
            for (j, x) in features.iter_mut().enumerate() {
                *x = s.records[i].features[j].ok_or(InputReason::MissingInput)?;
            }
            Ok(crate::LinearSample {
                features,
                outcome_bps: s.label(i).ok_or(InputReason::MissingInput)?,
            })
        })
        .collect::<Result<Vec<_>, InputReason>>()?;
    let fit = crate::fit_native_linear(&samples, variant.mask())?;
    Ok(NativeFit {
        intercept: fit.intercept_bps,
        coefficients: fit.coefficients,
    })
}
