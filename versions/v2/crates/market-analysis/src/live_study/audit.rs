use super::*;
impl LiveProcedureStudy {
    pub(super) fn input_reason(e: &StudyError) -> InputReason {
        match e {
            StudyError::Input(r) | StudyError::Evaluation(EvaluationError::Contract(r)) => *r,
            _ => InputReason::MissingInput,
        }
    }
    pub(super) fn poll_audited(
        &mut self,
        at: UnixMicros,
    ) -> Result<Option<ScheduledOrigin>, StudyError> {
        let before = self.schedule.cursor();
        let current = self.schedule.poll(at)?;
        for number in before..self.schedule.cursor() {
            if current.is_some_and(|s| s.number == number) {
                continue;
            }
            self.audit_missed(number);
        }
        Ok(current)
    }
    fn audit_missed(&mut self, number: usize) {
        let attempt = self.deferred.filter(|(n, _, _)| *n == number);
        self.audit.push(LiveSlotAudit {
            number,
            scheduled_us: self.schedule.planned(number).unwrap().0,
            attempted_at_us: attempt.map(|(_, at, _)| at),
            native_origin_us: None,
            record: None,
            reason: attempt.map_or(InputReason::Stale, |(_, _, r)| r),
        });
        if attempt.is_some() {
            self.deferred = None;
        }
    }
    pub(super) fn defer_transient(
        &mut self,
        at: UnixMicros,
        reason: InputReason,
    ) -> Result<(), StudyError> {
        let before = self.schedule.cursor();
        self.schedule.expire_only(at)?;
        for n in before..self.schedule.cursor() {
            self.audit_missed(n);
        }
        let n = self.schedule.cursor();
        if self.schedule.planned(n).is_some_and(|p| p.0 <= at) {
            self.deferred = Some((n, at, reason));
        }
        Ok(())
    }
    pub(super) fn transient(r: InputReason) -> bool {
        matches!(r, InputReason::Capacity | InputReason::OutOfOrder)
    }
    pub(super) fn audit_current(
        &mut self,
        slot: ScheduledOrigin,
        record: Option<usize>,
        reason: InputReason,
    ) {
        self.deferred = None;
        self.audit.push(LiveSlotAudit {
            number: slot.number,
            scheduled_us: slot.scheduled_us,
            attempted_at_us: Some(slot.actual_us),
            native_origin_us: record.map(|_| slot.actual_us),
            record,
            reason,
        });
    }
}
