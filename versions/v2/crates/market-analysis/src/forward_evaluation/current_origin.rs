//! A current question may reuse a fresh observed price without renewing endpoints.
use super::*;
impl ForwardEvaluator {
    pub(crate) fn validate_current_reference(
        &self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(), EvaluationError> {
        self.current_reference(input, c).map(|_| ())
    }
    fn current_reference(
        &self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<EvaluationReference, EvaluationError> {
        let (point, route) = self.read_reference(input, c)?;
        if point.received_at_us <= self.reference_floor {
            return Err(InputReason::Stale.into());
        }
        let old = self.last.ok_or(InputReason::MissingInput)?;
        if self.route.as_ref() != Some(&route)
            || (EvaluationReference {
                observed_at_us: old.observed_at_us,
                ..point
            }) != old
        {
            return Err(InputReason::MissingProvenance.into());
        }
        Ok(point)
    }
    /// Freeze a NEW actual-clock origin from the exact previously observed publication.
    /// Existing pending endpoint observations and their clocks are never touched.
    pub fn register_current_origin(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        forecast: Option<TerminalEstimate>,
    ) -> Result<usize, EvaluationError> {
        let point = self.current_reference(input, c)?;
        self.set_clock(c.as_of_us)?;
        let old = self.last.replace(point);
        let result = self.register_origin(forecast);
        self.last = old;
        result
    }
}
