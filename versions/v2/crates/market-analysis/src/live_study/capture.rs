use super::*;
impl LiveProcedureStudy {
    /// No input/model/native Arc is retained; only bounded scalar/provenance records.
    pub fn observe(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        model: Option<&Arc<BaselineEstimator>>,
        mut clock: impl FnMut() -> UnixMicros,
    ) -> Result<(), StudyError> {
        self.check_population(&input, c)?;
        self.control(c.as_of_us, &mut clock, true)?;
        if self.terminal() {
            return Ok(());
        }
        self.observed = self.observed.saturating_add(1);
        // Do not consume the500ms allowance on publication contention alone.
        if let Err(e) = self.inner_mut().observe(input.clone(), c) {
            let reason = Self::input_reason(&e);
            // Native lineage failure is genuine, even when its code is OutOfOrder.
            if let Some(slot) = self.poll_audited(c.as_of_us)? {
                self.audit_current(slot, None, reason);
            }

            return Err(e);
        }
        self.capture_scheduled(input, c, model, &mut clock)
    }
    fn check_population(
        &self,
        input: &AnalysisInputView,
        c: &AnalysisReadContext,
    ) -> Result<(), StudyError> {
        if !Arc::ptr_eq(&input.settings, self.settings())
            || !Arc::ptr_eq(&c.settings, self.settings())
        {
            return Err(InputReason::ForeignSettings.into());
        }
        let sampled = input.context.as_ref().is_some_and(|p| p.sampled.is_some());
        if sampled != self.protocol.uses_sampled_context() {
            return Err(InputReason::UnsupportedSchema.into());
        }
        self.check_budget(input.requested_owned_bytes().ok_or(InputReason::Capacity)?)?;
        Ok(())
    }
    /// Pending intent is independent of the latest endpoint's publication identity.
    pub fn has_due_origin(&self, at: UnixMicros) -> bool {
        !self.terminal()
            && self
                .schedule
                .planned(self.schedule.cursor())
                .is_some_and(|p| p.0 <= at)
    }
    /// Service a scheduled origin without re-observing the same endpoint publication.
    pub fn capture_current(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        model: Option<&Arc<BaselineEstimator>>,
        mut clock: impl FnMut() -> UnixMicros,
    ) -> Result<(), StudyError> {
        if self.terminal() {
            return Err(StudyError::NotReady);
        }
        self.check_population(&input, c)?;
        if !self.protocol.uses_sampled_context() {
            return Err(InputReason::WrongDefinition.into());
        }
        if let Err(e) = self.inner().validate_current_reference(input.clone(), c) {
            // Cached expiry is not new source-loss evidence. Keep the original slot allowance.
            if Self::input_reason(&e) == InputReason::Stale {
                self.control(c.as_of_us, &mut clock, false)?;
                if !self.terminal() {
                    self.defer_transient(c.as_of_us, InputReason::Stale)?;
                    self.unavailable = self.unavailable.saturating_add(1);
                }
                return Ok(());
            }
            self.suspend_reference(c.as_of_us, Self::input_reason(&e))?;
            return Err(e);
        }
        self.control(c.as_of_us, &mut clock, false)?;
        if self.terminal() {
            return Ok(());
        }
        self.capture_scheduled(input, c, model, &mut clock)
    }
    fn capture_scheduled(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        model: Option<&Arc<BaselineEstimator>>,
        mut clock: impl FnMut() -> UnixMicros,
    ) -> Result<(), StudyError> {
        let slot = self.poll_audited(c.as_of_us)?;
        let Some(slot) = slot else {
            return Ok(());
        };
        let result = if self.protocol.uses_sampled_context() {
            self.inner_mut().capture_current_origin(input, c)
        } else {
            self.inner_mut().capture_origin(input, c)
        };
        let id = match result {
            Ok(id) => id,
            Err(e) => {
                self.unavailable = self.unavailable.saturating_add(1);
                self.audit_current(slot, None, Self::input_reason(&e));
                return Err(e);
            }
        };
        let reason = self.inner().records()[id].model_reasons[2];
        self.audit_current(slot, Some(id), reason);
        if slot.phase != EvaluationPhase::Test {
            return Ok(());
        }
        let row = &self.inner().records()[id];
        let mut out = ProcedureOrigin {
            slot,
            record: Some(id),
            digest: None,
            model: None,
            forecast: None,
            reason: InputReason::NotAdmitted,
            issued_at_us: None,
        };
        if row.eligible.iter().all(|v| *v) {
            if let Some(m) = model.filter(|m| Arc::ptr_eq(m.settings(), self.settings())) {
                let n = m.manifest().identity.kind.scalar_count();
                let values = row
                    .features
                    .iter()
                    .take(n)
                    .copied()
                    .collect::<Option<Vec<_>>>();
                if let Some(values) = values {
                    if let Ok(p) = m.artifact().shadow_estimate(&values, c.as_of_us) {
                        let completed = clock();
                        if completed >= c.as_of_us
                            && completed - c.as_of_us
                                < self
                                    .settings()
                                    .operation_profile()
                                    .policy
                                    .decision_cadence_us
                            && completed < slot.deadline_us
                            && m.artifact().validate_at(self.settings(), completed).is_ok()
                        {
                            out.forecast = Some(p.terminal);
                            out.digest = Some(m.artifact().digest());
                            out.model = Some(m.manifest().identity.clone());
                            out.reason = InputReason::None;
                            out.issued_at_us = Some(completed);
                        } else {
                            out.reason = InputReason::Stale;
                        }
                    }
                }
            }
        } else {
            out.reason = row.model_reasons[2];
        }
        self.origins.push(out);
        self.check_budget(0)?;
        Ok(())
    }
}
