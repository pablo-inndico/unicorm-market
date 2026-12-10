//! Separate bounded research consumer. Never attached to the canonical/runtime path.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
mod current_origin;
mod model;
mod reference;
pub(crate) use reference::outcome;
mod rejection;
pub use model::score_terminal_return;
const RESERVE: usize = 65536;
pub struct ForwardEvaluator {
    plan: ForwardEvaluationPlan,
    rows: Vec<EvaluationRow>,
    clock: Option<UnixMicros>,
    reference_floor: UnixMicros,
    last: Option<EvaluationReference>,
    route: Option<String>,
    model: Option<Arc<crate::PreparedBaseline>>,
    endpoint_grace_us: UnixMicros,
}
impl ForwardEvaluator {
    pub fn new(plan: ForwardEvaluationPlan) -> Result<Self, EvaluationError> {
        if plan.schema_version != FORWARD_EVALUATION_SCHEMA_VERSION {
            return Err(InputReason::UnsupportedSchema.into());
        }
        let windows = [plan.fit, plan.calibration, plan.test];
        if windows.iter().any(|w| w.start_us >= w.end_us)
            || plan.fit.end_us > plan.calibration.start_us
            || plan.calibration.end_us > plan.test.start_us
        {
            return Err(InputReason::FutureInput.into());
        }
        if plan.max_rows == 0 || plan.max_rows > MAX_EVALUATION_ROWS {
            return Err(InputReason::Capacity.into());
        }
        let bytes = plan
            .settings
            .requested_allocation_bytes()
            .ok_or(InputReason::Capacity)?
            .saturating_add(std::mem::size_of::<Self>() + 16 + RESERVE + 256)
            .saturating_add(plan.max_rows * std::mem::size_of::<EvaluationRow>());
        if bytes > plan.available_bytes.min(MAX_EVALUATION_BYTES) {
            return Err(InputReason::Capacity.into());
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(plan.max_rows)
            .map_err(|_| InputReason::Capacity)?;
        let evaluator = Self {
            plan,
            rows,
            clock: None,
            reference_floor: 0,
            last: None,
            route: None,
            model: None,
            endpoint_grace_us: 0,
        };
        evaluator.check_budget(0)?;
        Ok(evaluator)
    }
    /// Lets the horizon reference be observed up to `grace` after the deadline.
    #[must_use]
    pub fn with_endpoint_grace(self, grace: UnixMicros) -> Self {
        Self {
            endpoint_grace_us: grace,
            ..self
        }
    }
    #[must_use]
    pub fn endpoint_grace_us(&self) -> UnixMicros {
        self.endpoint_grace_us
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.plan.settings
    }
    pub fn plan(&self) -> &ForwardEvaluationPlan {
        &self.plan
    }
    pub fn rows(&self) -> &[EvaluationRow] {
        &self.rows
    }
    pub fn model(&self) -> Option<&Arc<crate::PreparedBaseline>> {
        self.model.as_ref()
    }
    pub fn route(&self) -> Option<&str> {
        self.route.as_deref()
    }
    pub fn clock(&self) -> Option<UnixMicros> {
        self.clock
    }
    pub fn requested_bytes(&self) -> Result<usize, EvaluationError> {
        let settings = self
            .settings()
            .requested_allocation_bytes()
            .ok_or(InputReason::Capacity)?;
        let model = self
            .model
            .as_ref()
            .map_or(Some(0), |m| m.requested_owned_bytes())
            .ok_or(InputReason::Capacity)?;
        Ok(settings
            .saturating_add(model)
            .saturating_add(std::mem::size_of::<Self>() + 16 + RESERVE + 256)
            .saturating_add(self.rows.capacity() * std::mem::size_of::<EvaluationRow>()))
    }
    fn check_budget(&self, extra: usize) -> Result<(), EvaluationError> {
        if self.requested_bytes()?.saturating_add(extra)
            > self.plan.available_bytes.min(MAX_EVALUATION_BYTES)
        {
            Err(InputReason::Capacity.into())
        } else {
            Ok(())
        }
    }
    fn set_clock(&mut self, now: UnixMicros) -> Result<(), EvaluationError> {
        if self.clock.is_some_and(|old| now < old) {
            return Err(EvaluationError::ClockReversed);
        }
        self.clock = Some(now);
        Ok(())
    }
    /// Explicit artificial clock. No read-clock argument can expose a future label.
    pub fn advance(&mut self, now: UnixMicros) -> Result<(), EvaluationError> {
        self.set_clock(now)?;
        self.finalize(now, true);
        Ok(())
    }
    /// Freeze this observed origin once. Forecasts are research-only caller outputs.
    pub fn register_origin(
        &mut self,
        forecast: Option<TerminalEstimate>,
    ) -> Result<usize, EvaluationError> {
        if self.rows.len() == self.plan.max_rows {
            return Err(InputReason::Capacity.into());
        }
        let at = self.clock.ok_or(InputReason::MissingInput)?;
        let origin = self
            .last
            .filter(|s| s.observed_at_us == at)
            .ok_or(InputReason::MissingInput)?;
        if self.rows.last().is_some_and(|r| r.origin_us == at) {
            return Err(EvaluationError::DuplicateOrigin);
        }
        let (phase, window) = [
            (EvaluationPhase::Fit, self.plan.fit),
            (EvaluationPhase::Calibration, self.plan.calibration),
            (EvaluationPhase::Test, self.plan.test),
        ]
        .into_iter()
        .find(|(_, w)| at >= w.start_us && at < w.end_us)
        .ok_or(EvaluationError::OutsideWindow)?;
        if forecast.is_some() {
            if phase != EvaluationPhase::Test {
                return Err(EvaluationError::WrongPhase);
            }
            let model = self.model.as_ref().ok_or(InputReason::MissingArtifact)?;
            model.validate_at(self.settings(), at)?;
            model::validate_forecast(forecast.ok_or(InputReason::MissingInput)?)?;
        }
        let deadline = at
            .checked_add(self.settings().candidate().operation_horizon_us)
            .ok_or(InputReason::OutOfRange)?;
        let closes = deadline.saturating_add(self.endpoint_grace_us);
        let state = if closes >= window.end_us {
            EvaluationLabelState::Excluded(EvaluationExclusion::BoundaryOverlap)
        } else if phase == EvaluationPhase::Test
            && self.rows.iter().rev().any(|r| {
                r.phase == phase
                    && !matches!(r.state, EvaluationLabelState::Excluded(_))
                    && at <= r.deadline_us.saturating_add(self.endpoint_grace_us)
            })
        {
            EvaluationLabelState::Excluded(EvaluationExclusion::HeldOutOverlap)
        } else {
            EvaluationLabelState::Pending
        };
        let id = self.rows.len();
        self.rows.push(EvaluationRow {
            phase,
            origin_us: at,
            deadline_us: deadline,
            origin,
            forecast,
            endpoint: Some(origin),
            state,
        });
        Ok(id)
    }
    pub fn label(
        &self,
        id: usize,
        phase: EvaluationPhase,
    ) -> Result<&EvaluationOutcome, EvaluationError> {
        let row = self.rows.get(id).ok_or(InputReason::MissingInput)?;
        if row.phase != phase {
            return Err(EvaluationError::WrongPhase);
        }
        match &row.state {
            EvaluationLabelState::Pending => Err(EvaluationError::NotMature),
            EvaluationLabelState::Excluded(r) => Err(EvaluationError::Excluded(*r)),
            EvaluationLabelState::Matured(outcome) => Ok(outcome),
        }
    }
    fn finalize(&mut self, at: UnixMicros, inclusive: bool) {
        let cadence = self
            .settings()
            .operation_profile()
            .policy
            .decision_cadence_us;
        let grace = self.endpoint_grace_us;
        for row in &mut self.rows {
            let closes = row.deadline_us.saturating_add(grace);
            if row.state != EvaluationLabelState::Pending
                || closes > at
                || (!inclusive && closes == at)
            {
                continue;
            }
            row.state = match reference::outcome_with_grace(row, cadence, grace) {
                Ok(y) => EvaluationLabelState::Matured(y),
                Err(r) => EvaluationLabelState::Excluded(r),
            };
        }
    }
    fn censor(&mut self, reason: InputReason) {
        self.last = None;
        for row in &mut self.rows {
            if row.state == EvaluationLabelState::Pending {
                row.state =
                    EvaluationLabelState::Excluded(EvaluationExclusion::InvalidSource(reason));
            }
        }
    }
}
