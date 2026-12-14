//! Optional real-study owner. Native clocks/outcomes are reused, never synthesized.
use crate::{BaselineEstimator, StatisticalStudy, StudyReport};
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
mod audit;
mod authority;
mod capture;
mod clock;
mod report;
mod sampled;
pub use authority::ProcedureQualification;
pub(crate) use authority::qualify_procedure_model;
pub use report::LiveProcedureReport;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveStudyState {
    Bootstrap,
    Evaluating,
    Accepted,
    Rejected,
    Inconclusive,
}
#[derive(Clone, Debug)]
pub struct LiveSlotAudit {
    pub number: usize,
    pub scheduled_us: UnixMicros,
    pub attempted_at_us: Option<UnixMicros>,
    pub native_origin_us: Option<UnixMicros>,
    pub record: Option<usize>,
    pub reason: InputReason,
}
#[derive(Clone, Debug)]
pub struct ProcedureOrigin {
    pub slot: ScheduledOrigin,
    pub record: Option<usize>,
    pub digest: Option<ArtifactDigest>,
    pub model: Option<ModelIdentity>,
    pub forecast: Option<TerminalEstimate>,
    pub reason: InputReason,
    pub issued_at_us: Option<UnixMicros>,
}
pub struct LiveProcedureStudy {
    protocol: Arc<FrozenStudyProtocol>,
    schedule: LiveSchedule,
    study: Option<StatisticalStudy>,
    origins: Vec<ProcedureOrigin>,
    state: LiveStudyState,
    reason: InputReason,
    seal_attempted: bool,
    report: Option<LiveProcedureReport>,
    qualification: Option<Arc<ProcedureQualification>>,
    last_clock: Option<UnixMicros>,
    pub observed: u64,
    pub unavailable: u64,
    audit: Vec<LiveSlotAudit>,
    deferred: Option<(usize, UnixMicros, InputReason)>,
}
impl LiveProcedureStudy {
    pub fn new(protocol: Arc<FrozenStudyProtocol>) -> Result<Self, StudyError> {
        let schedule = LiveSchedule::new(protocol.clone())?;
        let study = StatisticalStudy::new(protocol.clone())?;
        let mut origins = Vec::new();
        origins
            .try_reserve_exact(642)
            .map_err(|_| InputReason::Capacity)?;
        let mut audit = Vec::new();
        audit
            .try_reserve_exact(MAX_EVALUATION_ROWS)
            .map_err(|_| InputReason::Capacity)?;
        let s = Self {
            protocol,
            schedule,
            study: Some(study),
            origins,
            state: LiveStudyState::Bootstrap,
            reason: InputReason::Warming,
            seal_attempted: false,
            report: None,
            qualification: None,
            last_clock: None,
            observed: 0,
            unavailable: 0,
            audit,
            deferred: None,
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
    pub fn state(&self) -> LiveStudyState {
        self.state
    }
    pub fn reason(&self) -> InputReason {
        self.reason
    }
    pub fn inner(&self) -> &StatisticalStudy {
        self.study
            .as_ref()
            .expect("study remains live until final report")
    }
    pub fn origins(&self) -> &[ProcedureOrigin] {
        &self.origins
    }
    pub fn slot_audit(&self) -> &[LiveSlotAudit] {
        &self.audit
    }
    pub fn report(&self) -> Option<&LiveProcedureReport> {
        self.report.as_ref()
    }
    pub fn qualification(&self) -> Option<&Arc<ProcedureQualification>> {
        self.qualification.as_ref()
    }
    pub fn missed_slots(&self) -> usize {
        self.schedule.missed()
    }
    /// Latest instant this study accepted; an earlier control instant is refused.
    pub fn clock(&self) -> Option<UnixMicros> {
        self.last_clock
    }
    pub fn terminal(&self) -> bool {
        matches!(
            self.state,
            LiveStudyState::Accepted | LiveStudyState::Rejected | LiveStudyState::Inconclusive
        )
    }
    pub fn requested_bytes(&self) -> Result<usize, StudyError> {
        let inner = match &self.study {
            Some(s) => s.requested_bytes()?,
            None => self.report.as_ref().map_or(0, |r| r.fixed.requested_bytes),
        };
        Ok(inner
            .saturating_add(self.schedule.requested_bytes())
            .saturating_add(642 * 2048)
            .saturating_add(self.audit.capacity() * std::mem::size_of::<LiveSlotAudit>())
            .saturating_add(std::mem::size_of::<Self>() + 256 * 1024))
    }
    fn check_budget(&self, extra: usize) -> Result<(), StudyError> {
        if self.requested_bytes()?.saturating_add(extra) > self.protocol.timeline().available_bytes
        {
            Err(InputReason::Capacity.into())
        } else {
            Ok(())
        }
    }
    pub fn stop(&mut self, at: UnixMicros, reason: InputReason) -> Result<(), StudyError> {
        if self.last_clock.is_some_and(|t| at < t) {
            return Err(InputReason::OutOfOrder.into());
        }
        if let Some(inner) = self.study.as_mut() {
            inner.timeline_reject(reason, at)?;
        }
        for n in self.schedule.cursor()..self.schedule.len() {
            self.audit.push(LiveSlotAudit {
                number: n,
                scheduled_us: self.schedule.planned(n).unwrap().0,
                attempted_at_us: None,
                native_origin_us: None,
                record: None,
                reason,
            });
        }
        self.schedule.cancel_remaining();
        self.qualification = None;
        self.last_clock = Some(at);
        self.reason = reason;
        self.state = LiveStudyState::Inconclusive;
        Ok(())
    }
}
