use super::*;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};
use v2_market_dataset::continuation::{CandidateFramingSummary, CandidateWriter};
use v2_market_observation::RpiContinuationRow;
pub(super) const EMPTY: RpiContinuationRow = RpiContinuationRow {
    receive_time_us: 0,
    total_quantity: 0.0,
    rpi_quantity: None,
    missing_provider_quantity: false,
};
/// Immutable historical bytes sealed after end/File close and original cursor
/// validation. Contains no cursor/directory; publication independently checks
/// original request authority, stops, current base and stored deadline.
pub(super) struct Completed {
    pub serial: u64,
    pub summary: CandidateFramingSummary,
    pub path: Arc<PathBuf>,
    pub parent: Arc<AtomicBool>,
    pub deadline: Instant,
}
pub(super) struct Session {
    pub intent: Arc<Intent>,
    pub capture: Option<Box<ParentCapture>>,
    pub parent: Arc<AtomicBool>,
    pub deadline: Instant,
    pub writer: Option<CandidateWriter>,
    pub phase: u8,
    pub scratch: [u8; CandidateWriter::MAX_STATE_PAYLOAD_BYTES],
    pub rows: [RpiContinuationRow; CandidateWriter::MAX_ROWS_PER_FRAME],
    pub rows_written: u32,
    pub frames: u64,
    pub terminal: bool,
    pub path: Option<Arc<PathBuf>>,
    pub summary: Option<CandidateFramingSummary>,
    #[cfg(all(test, unix))]
    pub original: Option<std::fs::File>,
    #[cfg(all(test, unix))]
    pub prepared: bool,
}
/// Owned by retained SupervisorState outside its catch/unwind boundaries.
pub(in crate::observation_pipeline) struct Worker {
    pub(super) control: Arc<Control>,
    session: Option<Box<Session>>,
    completed: Option<Completed>,
    release: Option<u64>,
    pub(super) held: Option<Arc<Intent>>,
    pending: Option<Arc<TerminalOutcome>>,
    terminal_published: bool,
    panic: Option<ManuallyDrop<Panic>>,
    disposal_failed: bool,
}
impl Worker {
    /// TEST-only borrowed identity; capture destruction does not prove File close.
    #[cfg(test)]
    pub(super) fn original_capture_for_test(&self) -> Option<(&ParentCapture, bool)> {
        let session = self.session.as_ref()?;
        Some((session.capture.as_deref()?, session.writer.is_some()))
    }
    pub(in crate::observation_pipeline) fn new(control: Arc<Control>) -> Self {
        Self {
            control,
            session: None,
            completed: None,
            release: None,
            held: None,
            pending: None,
            terminal_published: false,
            panic: None,
            disposal_failed: false,
        }
    }
    pub(in crate::observation_pipeline) fn initialized(&self, child: &Arc<AtomicBool>) {
        self.control.initialized(child);
    }
    pub(in crate::observation_pipeline) fn ready(&self, capture: &BaseCaptureRunId) {
        self.control.ready(capture);
    }
    pub(in crate::observation_pipeline) fn tick(
        &mut self,
        root: &Path,
        current: Option<&BaseCaptureRunId>,
        running: &AtomicBool,
    ) {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            if !self.flush_terminal() || self.panic.is_some() || self.disposal_failed {
                return;
            }
            self.inner(root, current, running);
        })) {
            self.panic = Some(ManuallyDrop::new(payload));
            if let Some(session) = self.session.as_mut() {
                session.invalidate();
            }
            self.note_failure("export operation panicked", true);
        }
    }
    fn inner(&mut self, root: &Path, current: Option<&BaseCaptureRunId>, running: &AtomicBool) {
        if let Some(serial) = self.release {
            if !self.control.released(serial) {
                return;
            }
            self.release = None;
            self.held = None;
            self.pending = None;
            self.terminal_published = false;
        }
        if let Some(done) = self.completed.as_ref() {
            let serial = done.serial;
            let result = self.control.commit(done, current, running);
            match result {
                status::Commit::Deferred => return,
                status::Commit::Rejected => {
                    self.note_failure("candidate publication rejected", false)
                }
                status::Commit::Published => {}
            }
            self.release = Some(serial);
            self.completed = None;
            return;
        }
        if self.session.is_none() {
            let Some(mut queued) = self.control.take() else {
                return;
            };
            self.held = Some(queued.intent.clone());
            if let Some(payload) = queued.panic.take() {
                self.panic = Some(payload);
                self.note_failure("export construction panicked", true);
                return;
            }
            self.session = Some(Session::new(queued));
        }
        let session = self.session.as_mut().unwrap();
        let serial = session.intent.serial;
        match session.step(&self.control, root, current, running) {
            Ok(false) => {}
            Ok(true) => match session.close_data(&self.control, current, running) {
                Ok(Some(done)) => {
                    self.completed = Some(done);
                    drop(self.session.take());
                }
                Ok(None) => {}
                Err(reason) => self.reject(serial, reason),
            },
            Err(reason) => self.reject(serial, reason),
        }
    }
    pub(super) fn reject(&mut self, serial: u64, reason: &'static str) {
        self.note_failure(reason, false);
        if let Some(session) = self.session.as_mut() {
            session.invalidate();
        }
        drop(self.session.take());
        self.completed = None;
        self.release = Some(serial);
    }
    fn note_failure(&mut self, reason: &'static str, quarantined: bool) {
        if self.pending.is_some() {
            return;
        }
        let Some(intent) = self.held.clone() else {
            return;
        };
        let fence = self
            .session
            .as_ref()
            .and_then(|s| s.capture.as_ref().map(|c| c.as_ref().as_ref().fence))
            .or_else(|| self.completed.as_ref().map(|c| c.summary.scope.fence));
        let path = self
            .session
            .as_ref()
            .and_then(|s| s.path.clone())
            .or_else(|| self.completed.as_ref().map(|c| c.path.clone()));
        self.pending = Some(Arc::new(TerminalOutcome {
            intent,
            failure: BoundedFailure::new(reason),
            quarantined,
            fence,
            path,
        }));
    }
    fn flush_terminal(&mut self) -> bool {
        if self.terminal_published {
            return true;
        }
        let Some(outcome) = self.pending.as_ref() else {
            return true;
        };
        if !self.control.failure(outcome) {
            return false;
        }
        self.terminal_published = true;
        true
    }
    /// Actor-only retirement; failure publication never substitutes for teardown.
    pub(in crate::observation_pipeline) fn retire(&mut self, terminal: bool) -> bool {
        if terminal {
            self.control.stop();
        }
        if self.disposal_failed || self.control.uncertain.load(Ordering::Acquire) {
            return false;
        }
        if !self.control.unready() {
            return false;
        }
        if self.session.is_none() {
            if let Some(mut queued) = self.control.take() {
                self.held = Some(queued.intent.clone());
                if let Some(payload) = queued.panic.take() {
                    self.panic = Some(payload);
                    self.note_failure("export construction panicked", true);
                }
                if let Some(capture) = queued.capture.take() {
                    capture.cancel();
                    drop(capture);
                }
            }
        }
        if self.release.is_none() {
            self.note_failure("export cancelled during retirement", false);
        }
        if let Some(session) = self.session.as_mut() {
            session.invalidate();
        }
        drop(self.session.take());
        self.completed = None;
        if !self.flush_terminal() {
            return false;
        }
        if let Some(payload) = self.panic.take() {
            if let Err(payload) =
                catch_unwind(AssertUnwindSafe(|| drop(ManuallyDrop::into_inner(payload))))
            {
                self.panic = Some(ManuallyDrop::new(payload));
                self.disposal_failed = true;
                return false;
            }
        }
        if let Some(serial) = self
            .held
            .as_ref()
            .map(|intent| intent.serial)
            .or(self.release)
        {
            if !self.control.released(serial) {
                return false;
            }
            self.held = None;
            self.release = None;
            self.pending = None;
            self.terminal_published = false;
        }
        !self.control.has_ownership()
    }
}
