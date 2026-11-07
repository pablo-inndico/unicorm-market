use super::*;
use v2_market_observation::continuation::ProcessingFence;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) enum Phase {
    Idle,
    Requested,
    Capturing,
    Queued,
    Streaming,
    CancelRequested,
    Complete,
    Failed,
    Quarantined,
}
/// Operational metadata only; prefix/origin coverage is ALWAYS unproven here.
#[derive(Clone)]
pub(in crate::observation_pipeline) struct Status {
    pub settings: SharedSettingsSnapshot,
    pub serial: u64,
    pub capture: Option<Arc<BaseCaptureRunId>>,
    pub phase: Phase,
    pub fence: Option<ProcessingFence>,
    pub rows_written: u32,
    pub frames_completed: u64,
    pub path: Option<Arc<PathBuf>>,
    pub failure: Option<BoundedFailure>,
    pub terminal: Option<Arc<TerminalOutcome>>,
}
/// One original-scope terminal cause, independent of the latest desired capture.
pub(in crate::observation_pipeline) struct TerminalOutcome {
    pub intent: Arc<Intent>,
    pub failure: BoundedFailure,
    pub quarantined: bool,
    pub fence: Option<ProcessingFence>,
    pub path: Option<Arc<PathBuf>>,
}
impl Status {
    pub(super) fn idle(settings: SharedSettingsSnapshot) -> Self {
        Self {
            settings,
            serial: 0,
            capture: None,
            phase: Phase::Idle,
            fence: None,
            rows_written: 0,
            frames_completed: 0,
            path: None,
            failure: None,
            terminal: None,
        }
    }
}
pub(super) enum Commit {
    Deferred,
    Rejected,
    Published,
}

/// One guard retains the original cause; no stale retry replaces a newer one.
pub(super) fn retain_terminal(state: &mut Meta, outcome: &Arc<TerminalOutcome>) -> bool {
    if let Some(previous) = &state.terminal {
        if previous.intent.serial == outcome.intent.serial {
            return Arc::ptr_eq(previous, outcome);
        }
        if previous.intent.serial > outcome.intent.serial {
            return false;
        }
    }
    state.terminal = Some(outcome.clone());
    state.quarantined |= outcome.quarantined;
    if state
        .desired
        .as_ref()
        .is_some_and(|i| i.serial == outcome.intent.serial)
    {
        state.status.phase = if outcome.quarantined {
            Phase::Quarantined
        } else {
            Phase::Failed
        };
        state.status.failure = Some(outcome.failure);
        state.status.fence = outcome.fence.or(state.status.fence);
        if outcome.path.is_some() {
            state.status.path = outcome.path.clone();
        }
    }
    true
}

impl Control {
    pub(in crate::observation_pipeline) fn status(&self) -> Option<Status> {
        let state = self.lock()?;
        if !Arc::ptr_eq(&state.status.settings, &self.settings) {
            return None;
        }
        let mut result = state.status.clone();
        result.terminal = state.terminal.clone();
        if state.status.phase == Phase::Complete {
            if !self.is_live() {
                return None;
            }
            let base = self.base.as_ref()?.try_read().ok()?;
            let capture = state.status.capture.as_ref()?;
            if !self.cancel.valid(state.status.serial)
                || !self.matches_base(&base, capture)
                || !state
                    .completed_parent
                    .as_ref()
                    .is_some_and(|p| p.load(Ordering::Acquire))
            {
                return None;
            }
            return (self.cancel.valid(result.serial) && self.is_live()).then_some(result);
        }
        Some(result)
    }
    pub(super) fn progress(
        &self,
        serial: u64,
        fence: ProcessingFence,
        rows: u32,
        frames: u64,
        path: Option<Arc<PathBuf>>,
    ) {
        if let Some(mut s) = self.lock() {
            if s.desired.as_ref().is_some_and(|v| v.serial == serial) {
                s.status.phase = Phase::Streaming;
                s.status.fence = Some(fence);
                s.status.rows_written = rows;
                s.status.frames_completed = frames;
                if path.is_some() {
                    s.status.path = path;
                }
            }
        }
    }
    pub(super) fn failure(&self, outcome: &Arc<TerminalOutcome>) -> bool {
        if !Arc::ptr_eq(&outcome.intent.settings, &self.settings) {
            return false;
        }
        self.lock()
            .is_some_and(|mut state| retain_terminal(&mut state, outcome))
    }
    /// Called ONLY after the actual session/cursor/File have been destroyed.
    pub(super) fn commit(
        &self,
        completed: &session::Completed,
        current: Option<&BaseCaptureRunId>,
        child_running: &AtomicBool,
    ) -> Commit {
        let serial = completed.serial;
        let summary = &completed.summary;
        let path = completed.path.clone();
        let parent = &completed.parent;
        let deadline = completed.deadline;
        let Some(base) = self.base.as_ref() else {
            return Commit::Rejected;
        };
        let Ok(base) = base.try_read() else {
            return Commit::Deferred;
        };
        if !self.matches_base(&base, &summary.scope.capture)
            || current != Some(&summary.scope.capture)
        {
            return Commit::Rejected;
        }
        let Some(mut s) = self.lock() else {
            return Commit::Deferred;
        };
        if Instant::now() >= deadline
            || !parent.load(Ordering::Acquire)
            || !child_running.load(Ordering::Acquire)
            || !self.is_live()
            || !self.cancel.valid(serial)
            || !Arc::ptr_eq(&summary.settings, &self.settings)
            || !s
                .active
                .as_ref()
                .is_some_and(|v| v.serial == serial && v.parent.load(Ordering::Acquire))
            || !s
                .desired
                .as_ref()
                .is_some_and(|v| v.serial == serial && v.capture.as_ref() == &summary.scope.capture)
        {
            return Commit::Rejected;
        }
        s.status.phase = Phase::Complete;
        s.status.fence = Some(summary.scope.fence);
        s.status.path = Some(path);
        s.status.rows_written = summary.rpi_rows;
        s.status.frames_completed = summary.frame_count;
        s.completed_parent = Some(parent.clone());
        if !self.cancel.valid(serial) || !child_running.load(Ordering::Acquire) {
            s.status.phase = Phase::CancelRequested;
            return Commit::Rejected;
        }
        Commit::Published
    }
}
