use crate::observation_pipeline::{
    cleanup::{ActorMonitor, ManagedActor},
    completion::JoinDisposition,
};
use std::{
    sync::{
        Arc, RwLock, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use v2_market_dataset::ObservationRecorderSet;

pub(super) mod finalization;
mod managed;
pub(in crate::observation_pipeline) use managed::ExitedSupervisorRecovery;
mod export;
mod recovery;
mod worker;

/// Only this actor module can construct this post-teardown proof.
pub(super) struct CompletedSupervisor(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LinkedRecorderState {
    RecordingDisabled,
    BaseCaptureUnavailable,
    RecorderStartFailed,
    RecorderUnavailable,
    RecorderSaturated,
    Ready,
}

#[derive(Clone)]
pub(super) struct LinkedRecorderSnapshot {
    pub(super) recorder: Option<Arc<ObservationRecorderSet>>,
    pub(super) state: LinkedRecorderState,
}

/// Native handles never live here: the process custodian owns every actual
/// spawned handle before this read/stop facade can escape its constructor.
pub(super) struct LinkedRecorderSupervisor {
    export: Option<Arc<super::continuation_export::Control>>,
    faulted: Arc<AtomicBool>,
    state: Arc<RwLock<LinkedRecorderSnapshot>>,
    monitor: ActorMonitor,
    _actor: Option<ManagedActor>,
}

/// Sequential TEST observations only; no atomic snapshot or recovery witness.
#[cfg(test)]
pub(super) struct FixtureDiagnostic {
    pub(super) running: bool,
    pub(super) faulted: bool,
    pub(super) joined: Option<JoinDisposition>,
    pub(super) failure: crate::observation_pipeline::completion::FailureRead,
    pub(super) publication: Option<(LinkedRecorderState, Option<usize>)>,
    pub(super) publication_poisoned: bool,
    pub(super) export_live_and_ownership_or_uncertain: Option<(bool, bool)>,
}
#[cfg(test)]
impl std::fmt::Debug for FixtureDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SequentialChildDiagnostic")
            .field("running", &self.running)
            .field("faulted", &self.faulted)
            .field("joined", &self.joined)
            .field("failure", &self.failure)
            .field("publication_if_readable", &self.publication)
            .field("publication_poisoned", &self.publication_poisoned)
            .field(
                "export_live_and_ownership_or_uncertain",
                &self.export_live_and_ownership_or_uncertain,
            )
            .finish()
    }
}

#[cfg(test)]
impl LinkedRecorderSupervisor {
    pub(super) fn fixture_diagnostic(&self) -> FixtureDiagnostic {
        let read = |state: &LinkedRecorderSnapshot| {
            (state.state, state.recorder.as_ref().map(Arc::strong_count))
        };
        let (publication, publication_poisoned) = match self.state.try_read() {
            Ok(state) => (Some(read(&state)), false),
            Err(TryLockError::Poisoned(error)) => (Some(read(&error.into_inner())), true),
            Err(TryLockError::WouldBlock) => (None, false),
        };
        FixtureDiagnostic {
            running: self.monitor.is_running(),
            faulted: self.faulted.load(Ordering::Acquire),
            joined: self.monitor.receipt().read().copied(),
            failure: self.monitor.receipt().failure().read(),
            publication,
            publication_poisoned,
            export_live_and_ownership_or_uncertain: self
                .export
                .as_ref()
                .map(|c| (c.is_live(), c.has_ownership())),
        }
    }
}

impl LinkedRecorderSupervisor {
    pub(super) fn initial_snapshot(&self) -> LinkedRecorderSnapshot {
        let observed = match self.state.read() {
            Ok(state) => state.clone(),
            Err(error) => {
                self.publication_failed();
                error.into_inner().clone()
            }
        };
        self.checked_snapshot(observed)
    }

    pub(super) fn try_snapshot(&self) -> Option<LinkedRecorderSnapshot> {
        let observed = match self.state.try_read() {
            Ok(state) => state.clone(),
            Err(TryLockError::Poisoned(error)) => {
                self.publication_failed();
                error.into_inner().clone()
            }
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(self.checked_snapshot(observed))
    }

    fn publication_failed(&self) {
        self.faulted.store(true, Ordering::Release);
        self.request_stop();
    }

    fn checked_snapshot(&self, mut observed: LinkedRecorderSnapshot) -> LinkedRecorderSnapshot {
        if self.faulted.load(Ordering::Acquire) || self.monitor.has_failure() {
            observed.state = LinkedRecorderState::RecorderUnavailable;
        }
        observed
    }

    pub(super) fn refresh_snapshot(&self, retained: &mut LinkedRecorderSnapshot) -> bool {
        let Some(observed) = self.try_snapshot() else {
            if self.faulted.load(Ordering::Acquire) || self.monitor.has_failure() {
                retained.state = LinkedRecorderState::RecorderUnavailable;
            }
            return false;
        };
        *retained = observed;
        true
    }

    pub(super) fn request_stop(&self) {
        if let Some(export) = self.export.as_ref() {
            export.stop();
        }
        self.monitor.request_stop();
    }

    pub(super) fn is_finished(&self) -> bool {
        self.monitor.receipt().read().is_some()
    }

    pub(super) fn recovery_complete(&self) -> bool {
        self.monitor
            .receipt()
            .read()
            .is_some_and(|outcome| match outcome {
                JoinDisposition::NotSpawned(_) => true,
                JoinDisposition::Joined(exit) => exit.cleanup_complete(),
            })
    }

    pub(super) fn stop_and_join(&self, timeout: Duration) -> Result<(), String> {
        self.request_stop();
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(outcome) = self.monitor.receipt().read() {
                return outcome
                    .result()
                    .map_err(|reason| reason.as_str().to_owned());
            }
            if Instant::now() >= deadline {
                return Err("linked recorder supervisor stop timed out".to_owned());
            }
            std::thread::yield_now();
        }
    }
}

impl Drop for LinkedRecorderSupervisor {
    fn drop(&mut self) {
        self.request_stop();
    }
}

#[cfg(test)]
mod tests;
