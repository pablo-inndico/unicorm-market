use super::*;
pub struct AdaptiveLearner {
    rows: AdaptiveRows,
    registry: Arc<ModelRegistry>,
    trial: Option<CandidateTrial>,
    status: ModelLifecycle,
    sequence: u64,
    next_due: UnixMicros,
}
impl AdaptiveLearner {
    pub fn new(
        settings: SharedSettingsSnapshot,
        registry: Arc<ModelRegistry>,
        at: UnixMicros,
    ) -> Result<Self, InputReason> {
        let rows = AdaptiveRows::new(settings.clone())?;
        registry.reset(settings.clone())?;
        let next_due = at
            .checked_add(settings.candidate().adaptive_model.update_interval_us)
            .ok_or(InputReason::OutOfRange)?;
        let mut status = ModelLifecycle::new(settings, at);
        status.next_due_us = Some(next_due);
        Ok(Self {
            rows,
            registry,
            trial: None,
            status,
            sequence: 0,
            next_due,
        })
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.rows.settings()
    }
    pub fn status(&self) -> &ModelLifecycle {
        &self.status
    }
    fn publish(&mut self, at: UnixMicros) {
        let mut mature = 0;
        let mut pending = 0;
        let mut excluded = 0;
        for r in self.rows.rows() {
            match r.temporal.state {
                EvaluationLabelState::Matured(_) => mature += 1,
                EvaluationLabelState::Pending => pending += 1,
                _ => excluded += 1,
            }
        }
        self.status.recorded = self.rows.rows().len();
        self.status.mature = mature;
        self.status.pending = pending;
        self.status.excluded = excluded;
        self.status.evicted = self.rows.evicted;
        self.status.assessed_at_us = at;
        self.status.requested_bytes = self.rows.requested_bytes().unwrap_or(usize::MAX);
        self.status.epoch = self.registry.epoch().unwrap_or(0);
        self.status.active_id = self
            .registry
            .lease(self.settings(), at)
            .map(|m| m.model.artifact().digest());
        self.status.candidate_id = self
            .trial
            .as_ref()
            .map(|t| t.candidate().artifact().digest());
        if let Some(t) = &self.trial {
            self.status.paired = t.paired();
            if let Some((a, c)) = t.means() {
                self.status.active_pinball_bps = Some(a);
                self.status.candidate_pinball_bps = Some(c);
            }
        }
        let _ = self.registry.publish_status(self.status.clone());
    }
    /// Advance actual time without re-observing a periodic native reference.
    pub fn advance(&mut self, at: UnixMicros) -> Result<(), InputReason> {
        self.rows.advance(at)?;
        self.publish(at);
        Ok(())
    }
    /// Preserve the fixed question while requiring a new post-outage endpoint.
    pub fn suspend_reference(&mut self, at: UnixMicros) -> Result<(), InputReason> {
        self.rows.suspend_reference(at)?;
        self.publish(at);
        Ok(())
    }
    pub fn invalidate(&mut self, at: UnixMicros, reason: InputReason) -> Result<(), InputReason> {
        self.rows.invalidate(at, reason)?;
        self.trial = None;
        self.status.state = LearningState::Retained;
        self.status.reason = "INPUT_INVALIDATED";
        self.publish(at);
        Ok(())
    }
    fn compare(
        &mut self,
        at: UnixMicros,
        clock: &mut impl FnMut() -> UnixMicros,
    ) -> Result<(), InputReason> {
        let Some(t) = self.trial.as_mut() else {
            return Ok(());
        };
        if self.registry.epoch() != Some(t.parent().epoch) {
            self.trial = None;
            self.status.state = LearningState::Retained;
            self.status.reason = "PARENT_CHANGED";
            return Ok(());
        }
        if let Some(origin) = t.pending_origin() {
            let row = self
                .rows
                .rows()
                .iter()
                .find(|r| r.temporal.origin_us == origin);
            match row.map(|r| (&r.temporal, r.temporal.state)) {
                Some((r, EvaluationLabelState::Matured(y))) => {
                    let p = r.endpoint.ok_or(InputReason::MissingInput)?;
                    t.complete(origin, y.return_bps, p.observed_at_us, at, p.generation)?;
                }
                Some((_, EvaluationLabelState::Pending)) => {}
                _ => t.cancel(),
            }
        }
        match t.decision() {
            TrialDecision::Promote => match self.registry.promote(t, at) {
                Ok(_) => {
                    self.status.state = LearningState::Promoted;
                    self.status.reason = "SHADOW_SCREEN_PASSED";
                    self.status.promotions = self.status.promotions.saturating_add(1);
                    self.trial = None;
                }
                Err(InputReason::Capacity) => {
                    self.status.state = LearningState::Retained;
                    self.status.reason = "MODEL_LEASE_OR_PUBLICATION_BUSY";
                }
                Err(_) => {
                    self.trial = None;
                    self.status.state = LearningState::Retained;
                    self.status.reason = "MODEL_EXPIRED_OR_PARENT_CHANGED";
                }
            },
            TrialDecision::Reject => {
                self.status.state = LearningState::Retained;
                self.status.reason = "SHADOW_SCREEN_REJECTED";
                self.trial = None;
            }
            TrialDecision::Pending => {
                if let Some(r) = self
                    .rows
                    .rows()
                    .back()
                    .filter(|r| r.temporal.origin_us == at)
                {
                    let _ = t.begin_checked(r.features, at, r.temporal.origin.generation, clock);
                }
            }
        }
        Ok(())
    }
    pub fn step(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        mut clock: impl FnMut() -> UnixMicros,
    ) -> Result<(), InputReason> {
        if let Err(e) = self.rows.observe(input, c) {
            self.trial = None;
            self.status.state = LearningState::Retained;
            self.status.reason = "INPUT_UNAVAILABLE";
            self.publish(c.as_of_us);
            return Err(e);
        }
        if self.registry.retire_expired(c.as_of_us)? {
            self.trial = None;
            self.status.state = LearningState::Stale;
            self.status.reason = "REFERENCE_EXPIRED";
        }
        self.compare(c.as_of_us, &mut clock)?;
        let mut at = c.as_of_us;
        if at >= self.next_due {
            if self.trial.is_some() {
                self.status.coalesced = self.status.coalesced.saturating_add(1);
                self.next_due = at
                    .checked_add(
                        self.settings()
                            .candidate()
                            .adaptive_model
                            .update_interval_us,
                    )
                    .ok_or(InputReason::OutOfRange)?;
            } else if self.registry.training_available() {
                let bootstrap = self.registry.lease(self.settings(), at).is_none();
                self.status.state = LearningState::Training;
                self.status.reason = "BOUNDED_ROLLING_RIDGE";
                self.publish(at);
                match self.rows.train_for(
                    self.sequence.checked_add(1).ok_or(InputReason::Capacity)?,
                    bootstrap,
                    clock,
                ) {
                    Ok(d) => {
                        at = d.sealed_at_us;
                        if let Some(reference) = d.reference {
                            self.registry.install_reference(reference, at)?;
                        }
                        let parent = self
                            .registry
                            .lease(self.settings(), at)
                            .ok_or(InputReason::MissingArtifact)?;
                        self.trial = Some(CandidateTrial::new(parent, d.candidate, at)?);
                        self.sequence += 1;
                        self.status.last_training_us = Some(at);
                        self.status.state = LearningState::Evaluating;
                        self.status.reason = "SHADOW_FUTURE_COMPARISON";
                        self.status.paired = 0;
                        self.next_due = at
                            .checked_add(
                                self.settings()
                                    .candidate()
                                    .adaptive_model
                                    .update_interval_us,
                            )
                            .ok_or(InputReason::OutOfRange)?;
                    }
                    Err(InputReason::Warming) => {
                        self.status.state = LearningState::Warming;
                        self.status.reason = "WAITING_FOR_128_FIT_128_LATER_CAL";
                    }
                    Err(e) => {
                        self.status.state = LearningState::Fault;
                        self.status.reason = "TRAINING_REFUSED";
                        self.publish(at);
                        return Err(e);
                    }
                }
            } else {
                self.status.state = LearningState::Retained;
                self.status.reason = "RETIRED_MODEL_LEASES";
            }
        }
        self.status.next_due_us = Some(self.next_due);
        self.publish(at);
        Ok(())
    }
}
