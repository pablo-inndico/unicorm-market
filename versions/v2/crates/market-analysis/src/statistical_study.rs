//! Isolated bounded research recorder; no runtime callback, I/O or admission output.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
mod bootstrap;
mod calendar;
pub use calendar::{
    CalendarBand, CalendarInference, CalendarSupport, calendar_paired_intervals, calendar_support,
};
mod capture;
mod fitting;
mod live_bridge;
mod model;
mod reporting;
pub(crate) use live_bridge::live_score_summary;
pub use live_bridge::{LivePairedScore, live_paired_intervals};
pub use model::ResearchStudyModel;
pub use reporting::StudyReport;
const RESERVE: usize = 2 * 1024 * 1024;
pub struct StatisticalStudy {
    protocol: Arc<FrozenStudyProtocol>,
    timeline: crate::ForwardEvaluator,
    records: Vec<StudyRecord>,
    models: Vec<ResearchStudyModel>,
    seal_attempted: bool,
    seal_reason: Option<StudyReason>,
    rejected_origins: usize,
}
impl StatisticalStudy {
    pub fn new(protocol: Arc<FrozenStudyProtocol>) -> Result<Self, StudyError> {
        // The live calendar campaign reads its horizon reference up to half a
        // cadence late, so a few milliseconds of jitter cannot exclude a label.
        let grace = if protocol.policy_version() == CALENDAR_LIVE_STUDY_VERSION {
            let settings = protocol.settings();
            settings.operation_profile().policy.decision_cadence_us / 2
        } else {
            0
        };
        let timeline =
            crate::ForwardEvaluator::new(protocol.timeline().clone())?.with_endpoint_grace(grace);
        let projected = timeline
            .requested_bytes()?
            .saturating_add(RESERVE)
            .saturating_add(MAX_EVALUATION_ROWS * std::mem::size_of::<StudyRecord>())
            .saturating_add(
                std::mem::size_of::<Self>() + std::mem::size_of::<FrozenStudyProtocol>() + 32,
            );
        if projected > protocol.timeline().available_bytes {
            return Err(InputReason::Capacity.into());
        }
        let mut records = Vec::new();
        records
            .try_reserve_exact(MAX_EVALUATION_ROWS)
            .map_err(|_| InputReason::Capacity)?;
        let s = Self {
            protocol,
            timeline,
            records,
            models: Vec::new(),
            seal_attempted: false,
            seal_reason: None,
            rejected_origins: 0,
        };
        s.check_budget(0)?;
        Ok(s)
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.protocol.settings()
    }
    pub fn protocol(&self) -> &Arc<FrozenStudyProtocol> {
        &self.protocol
    }
    pub fn recorded(&self) -> usize {
        self.records.len()
    }
    pub fn records(&self) -> &[StudyRecord] {
        &self.records
    }
    pub fn models(&self) -> &[ResearchStudyModel] {
        &self.models
    }
    pub fn timeline(&self) -> &crate::ForwardEvaluator {
        &self.timeline
    }
    pub fn requested_bytes(&self) -> Result<usize, StudyError> {
        Ok(self
            .timeline
            .requested_bytes()?
            .saturating_add(RESERVE)
            .saturating_add(self.records.capacity() * std::mem::size_of::<StudyRecord>())
            .saturating_add(
                std::mem::size_of::<Self>() + std::mem::size_of::<FrozenStudyProtocol>() + 32,
            ))
    }
    fn check_budget(&self, extra: usize) -> Result<(), StudyError> {
        if self.requested_bytes()?.saturating_add(extra) > self.protocol.timeline().available_bytes
        {
            Err(InputReason::Capacity.into())
        } else {
            Ok(())
        }
    }
    pub fn observe(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(), StudyError> {
        self.preflight_event(&input, c)?;
        self.timeline.observe(input, c)?;
        Ok(())
    }
    pub fn advance(&mut self, at: UnixMicros) -> Result<(), StudyError> {
        self.timeline.advance(at)?;
        Ok(())
    }
    /// Exactly one attempt, after calibration and before the first held-out origin.
    pub fn seal_models(&mut self, at: UnixMicros) -> Result<(), StudyError> {
        if self.seal_attempted {
            return Err(StudyError::AlreadySealed);
        }
        if at < self.protocol.timeline().calibration.end_us
            || at > self.protocol.timeline().test.start_us
            || self
                .timeline
                .rows()
                .iter()
                .any(|r| r.phase == EvaluationPhase::Test)
        {
            return Err(StudyError::SealWindow);
        }
        self.advance(at)?;
        self.seal_attempted = true;
        let fit = self.eligible_indices(EvaluationPhase::Fit, STUDY_FIT_ROWS);
        let cal = self.eligible_indices(EvaluationPhase::Calibration, STUDY_CALIBRATION_ROWS);
        if fit.len() < STUDY_FIT_ROWS {
            self.seal_reason = Some(StudyReason::InsufficientFit);
            return Ok(());
        }
        if cal.len() < STUDY_CALIBRATION_ROWS {
            self.seal_reason = Some(StudyReason::InsufficientCalibration);
            return Ok(());
        }
        match model::build_models(self, &fit, &cal) {
            Ok(models) => self.models = models,
            Err(_) => self.seal_reason = Some(StudyReason::NumericalFailure),
        }
        Ok(())
    }
    fn eligible_indices(&self, phase: EvaluationPhase, limit: usize) -> Vec<usize> {
        self.records
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.eligible.iter().all(|v| *v)
                    && self.timeline.rows()[r.timeline_index].phase == phase
                    && matches!(
                        self.timeline.rows()[r.timeline_index].state,
                        EvaluationLabelState::Matured(_)
                    )
            })
            .take(limit)
            .map(|(i, _)| i)
            .collect()
    }
    fn label(&self, i: usize) -> Option<f64> {
        match self.timeline.rows()[self.records[i].timeline_index].state {
            EvaluationLabelState::Matured(y) => Some(y.return_bps),
            _ => None,
        }
    }
}
