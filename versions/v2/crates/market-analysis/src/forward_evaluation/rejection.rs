use super::*;
impl ForwardEvaluator {
    /// Suspend endpoint candidates, retaining origins and strict scope/deadline guards.
    pub fn suspend_reference(&mut self, at: UnixMicros) -> Result<(), EvaluationError> {
        self.set_clock(at)?;
        self.reference_floor = self.reference_floor.max(at);
        for row in &mut self.rows {
            if row.state == EvaluationLabelState::Pending {
                row.endpoint = None;
            }
        }
        self.finalize(at, true);
        Ok(())
    }
    /// Preserve clock/finalization/loss semantics without admitting a rejected large lease.
    pub(crate) fn reject_observation(
        &mut self,
        reason: InputReason,
        at: UnixMicros,
    ) -> Result<(), EvaluationError> {
        self.set_clock(at)?;
        self.censor(reason);
        Ok(())
    }
}
