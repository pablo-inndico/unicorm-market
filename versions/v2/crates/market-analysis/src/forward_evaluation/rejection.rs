use super::*;
impl ForwardEvaluator {
    /// Preserve clock/finalization/loss semantics without admitting a rejected large lease.
    pub(crate) fn reject_observation(
        &mut self,
        reason: InputReason,
        at: UnixMicros,
    ) -> Result<(), EvaluationError> {
        self.set_clock(at)?;
        self.finalize(at, false);
        self.censor(reason);
        Ok(())
    }
}
