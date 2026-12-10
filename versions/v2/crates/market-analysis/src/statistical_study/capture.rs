use super::*;
use sha2::{Digest, Sha256};
impl StatisticalStudy {
    pub(super) fn preflight_event(
        &mut self,
        input: &AnalysisInputView,
        c: &AnalysisReadContext,
    ) -> Result<(), StudyError> {
        if let Err(error) = self.preflight(input, c) {
            let reason = match error {
                StudyError::Input(r) => r,
                _ => InputReason::MissingProvenance,
            };
            self.timeline.reject_observation(reason, c.as_of_us)?;
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn preflight(
        &self,
        input: &AnalysisInputView,
        c: &AnalysisReadContext,
    ) -> Result<(), StudyError> {
        if !Arc::ptr_eq(self.settings(), &c.settings)
            || !Arc::ptr_eq(self.settings(), &input.settings)
        {
            return Err(InputReason::ForeignSettings.into());
        }
        if c.sources.len() > 3 {
            return Err(InputReason::Capacity.into());
        }
        let mut bytes = input
            .requested_owned_bytes()
            .ok_or(InputReason::Capacity)?
            .saturating_add(65536)
            .saturating_add(c.sources.capacity() * std::mem::size_of::<SourceWatermark>());
        for s in &c.sources {
            bytes = bytes
                .saturating_add(s.instrument.capacity())
                .saturating_add(s.route.capacity());
        }
        self.check_budget(bytes)
    }
    pub fn capture_origin(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<usize, StudyError> {
        let result = self.capture(input, c);
        if result.is_err() {
            self.rejected_origins += 1;
        }
        result
    }
    pub(crate) fn capture_current_origin(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<usize, StudyError> {
        let result = self.capture_mode(input, c, true);
        if result.is_err() {
            self.rejected_origins += 1;
        }
        result
    }
    fn capture(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<usize, StudyError> {
        self.capture_mode(input, c, false)
    }
    fn capture_mode(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
        current: bool,
    ) -> Result<usize, StudyError> {
        self.preflight_event(&input, c)?;
        if self.records.len() == MAX_EVALUATION_ROWS {
            return Err(InputReason::Capacity.into());
        }
        if c.as_of_us >= self.protocol.timeline().test.start_us && !self.seal_attempted {
            return Err(StudyError::NotReady);
        }
        if !current {
            self.timeline.observe(input.clone(), c)?;
        }
        let selected = crate::admit_analysis_inputs(input, c)?;
        let mut eligible = [false; 3];
        let mut reasons = std::array::from_fn(|i| selected.metrics[i].reason);
        let mut model_reasons = [InputReason::None; 3];
        for (i, reading) in selected.metrics.iter().enumerate() {
            if reading
                .source
                .as_ref()
                .is_some_and(|s| !c.sources.iter().any(|x| *x == s.current))
            {
                reasons[i] = InputReason::OutOfOrder;
            }
        }
        for (i, kind) in [BaselineModel::B0, BaselineModel::B1, BaselineModel::C1]
            .into_iter()
            .enumerate()
        {
            let vector = crate::select_baseline_features(
                selected.clone(),
                &FeatureSchema::for_model(kind),
                c,
            );
            model_reasons[i] = vector.err().unwrap_or(InputReason::None);
            if let Some(r) = reasons
                .iter()
                .take(kind.scalar_count())
                .find(|r| **r != InputReason::None)
            {
                model_reasons[i] = *r;
            }
            eligible[i] = model_reasons[i] == InputReason::None;
        }
        if c.as_of_us >= self.protocol.timeline().test.start_us {
            let block = self
                .protocol
                .test_blocks()
                .iter()
                .find(|b| c.as_of_us >= b.start_us && c.as_of_us < b.end_us)
                .ok_or(InputReason::WrongScope)?;
            if c.as_of_us
                .checked_add(c.settings.candidate().operation_horizon_us)
                .is_none_or(|end| end >= block.end_us)
            {
                return Err(InputReason::WrongScope.into());
            }
        }
        let index = if current {
            self.timeline
                .register_current_origin(selected.input.clone(), c, None)?
        } else {
            self.timeline.register_origin(None)?
        };
        let row = &self.timeline.rows()[index];
        let features = std::array::from_fn(|i| selected.metrics[i].value);
        let mut predictions = [None; 7];
        if row.phase == EvaluationPhase::Test && eligible.iter().all(|v| *v) {
            for (i, m) in self.models.iter().enumerate() {
                predictions[i] = m.predict(features).ok();
            }
        }
        let provenance = std::array::from_fn(|k| {
            let s = if k == 0 {
                selected
                    .input
                    .context
                    .as_ref()
                    .and_then(|p| p.source.as_ref())
            } else {
                selected.metrics[if k == 1 { 4 } else { 5 }].source.as_ref()
            }?;
            Some(StudySourceStamp {
                route_sha256: Sha256::digest(s.current.route.as_bytes()).into(),
                generation: s.current.generation,
                sequence: s.current.sequence,
                publication_revision: s.publication_revision,
                event_at_us: s.event_at_us,
                received_at_us: s.received_at_us,
                calculated_at_us: s.calculated_at_us,
                published_at_us: s.published_at_us,
            })
        });
        let context_stratum = features[2]
            .zip(features[3])
            .map(|(fast, slow)| usize::from(fast > slow));
        self.records.push(StudyRecord {
            timeline_index: index,
            features,
            input_reasons: reasons,
            scopes: std::array::from_fn(|i| selected.metrics[i].scope),
            provenance,
            eligible,
            model_reasons,
            predictions,
            context_stratum,
        });
        Ok(index)
    }
}
