use super::*;
impl ForwardEvaluator {
    /// Pin one previously prepared artifact after calibration and before any test origin.
    /// This neither fits it nor declares statistical acceptance.
    pub fn pin_model(
        &mut self,
        model: Arc<crate::PreparedBaseline>,
        at: UnixMicros,
    ) -> Result<(), EvaluationError> {
        self.advance(at)?;
        if self.model.is_some() || self.rows.iter().any(|r| r.phase == EvaluationPhase::Test) {
            return Err(EvaluationError::ModelAlreadyPinned);
        }
        model.validate_at(self.settings(), at)?;
        let a = model.artifact();
        if at < self.plan.calibration.end_us
            || a.fit_started_us < self.plan.fit.start_us
            || a.manifest.fit_through_us >= self.plan.fit.end_us
            || a.calibration_started_us < self.plan.calibration.start_us
            || a.manifest.calibration_through_us >= self.plan.calibration.end_us
        {
            return Err(InputReason::FutureInput.into());
        }
        self.check_budget(model.requested_owned_bytes().ok_or(InputReason::Capacity)?)?;
        self.model = Some(model);
        Ok(())
    }
}
pub(super) fn validate_forecast(q: TerminalEstimate) -> Result<(), InputReason> {
    if [q.center_bps, q.q10_bps, q.q50_bps, q.q90_bps]
        .into_iter()
        .any(|v| !v.is_finite())
    {
        Err(InputReason::NonFinite)
    } else if q.q10_bps > q.q50_bps || q.q50_bps > q.q90_bps {
        Err(InputReason::InvalidRange)
    } else {
        Ok(())
    }
}
/// Proper quantile and central-80% interval scores; all numerical outputs are bps.
/// These diagnostics do not evaluate fees, first passage, Risk or model admission.
pub fn score_terminal_return(
    y: v2_runtime_core::BasisPoints,
    q: TerminalEstimate,
) -> Result<EvaluationScores, InputReason> {
    validate_forecast(q)?;
    if !y.is_finite() {
        return Err(InputReason::NonFinite);
    }
    let mut loss = [0.; 3];
    for (k, (tau, quantile)) in [(0.1, q.q10_bps), (0.5, q.q50_bps), (0.9, q.q90_bps)]
        .into_iter()
        .enumerate()
    {
        let residual = y - quantile;
        loss[k] = residual * (tau - if residual < 0. { 1. } else { 0. });
        if !residual.is_finite() || !loss[k].is_finite() {
            return Err(InputReason::NonFinite);
        }
    }
    let width = q.q90_bps - q.q10_bps;
    let penalty = if y < q.q10_bps {
        q.q10_bps - y
    } else if y > q.q90_bps {
        y - q.q90_bps
    } else {
        0.
    };
    let interval = width + 10. * penalty;
    let mean = loss.iter().map(|v| v / 3.).sum::<f64>();
    if [width, penalty, interval, mean]
        .into_iter()
        .any(|v| !v.is_finite())
    {
        return Err(InputReason::NonFinite);
    }
    Ok(EvaluationScores {
        pinball_bps: loss,
        mean_pinball_bps: mean,
        covered: y >= q.q10_bps && y <= q.q90_bps,
        width_bps: width,
        interval_score_bps: interval,
    })
}
