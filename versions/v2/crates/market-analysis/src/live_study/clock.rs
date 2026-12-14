use super::*;
impl LiveProcedureStudy {
    /// Called for clock/health gaps too; interruption never invents a new endpoint.
    pub fn advance(&mut self, at: UnixMicros) -> Result<(), StudyError> {
        self.advance_checked(at, || at)
    }
    pub fn advance_checked(
        &mut self,
        at: UnixMicros,
        post_seal: impl FnOnce() -> UnixMicros,
    ) -> Result<(), StudyError> {
        self.control(at, post_seal, false)
    }
    pub(super) fn control(
        &mut self,
        at: UnixMicros,
        post_seal: impl FnOnce() -> UnixMicros,
        observation_follows: bool,
    ) -> Result<(), StudyError> {
        if self.terminal() {
            return Err(StudyError::NotReady);
        }
        if self.last_clock.is_some_and(|t| at < t) {
            return Err(InputReason::OutOfOrder.into());
        }
        self.last_clock = Some(at);
        if !self.seal_attempted && at >= self.protocol.timeline().calibration.end_us {
            self.seal_attempted = true;
            if at >= self.protocol.timeline().test.start_us {
                return self.stop(at, InputReason::FutureInput);
            }
            self.inner_mut().seal_models(at)?;
            let completed = post_seal();
            if completed < at || completed >= self.protocol.timeline().test.start_us {
                return self.stop(completed.max(at), InputReason::FutureInput);
            }
            self.last_clock = Some(completed);
            if self.inner().models().len() != 7 {
                return self.stop(completed, InputReason::Warming);
            }
            self.state = LiveStudyState::Evaluating;
            self.reason = InputReason::None;
        }
        if at >= self.protocol.timeline().test.end_us {
            self.poll_audited(at)?;
            self.finish(at)?;
        } else if !observation_follows {
            self.inner_mut().advance(at)?;
        }
        Ok(())
    }
    pub(super) fn inner_mut(&mut self) -> &mut StatisticalStudy {
        self.study.as_mut().expect("live study")
    }
    /// Source revocation censors pending labels via the existing rejection seam.
    pub fn invalidate(&mut self, at: UnixMicros, reason: InputReason) -> Result<(), StudyError> {
        if self.terminal() {
            return Err(StudyError::NotReady);
        }
        self.inner_mut().timeline_reject(reason, at)?;
        self.unavailable_input(at, reason)
    }
    /// A missing input consumes only its intended slot, not a fabricated market origin.
    pub fn unavailable_input(
        &mut self,
        at: UnixMicros,
        reason: InputReason,
    ) -> Result<(), StudyError> {
        self.advance(at)?;
        if !self.terminal() {
            if Self::transient(reason) {
                self.defer_transient(at, reason)?;
            } else if let Some(slot) = self.poll_audited(at)? {
                self.audit_current(slot, None, reason);
            }
        }
        self.unavailable = self.unavailable.saturating_add(1);
        Ok(())
    }
}
