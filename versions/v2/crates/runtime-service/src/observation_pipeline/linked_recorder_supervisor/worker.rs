use std::{
    any::Any,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_dataset::{
    BaseCaptureRunId, DatasetRecorderStatus, ObservationRecorderLifecycle, ObservationRecorderSet,
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    LinkedRecorderSnapshot, LinkedRecorderState,
    finalization::{FailureSummary, capture_health},
};
use crate::observation_pipeline::{
    linked_recorder::{BaseCaptureProbe, probe_base_capture, start_linked_recorder},
    open_interest_audit::CaptureBindingAuthority,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RecoveryPoint {
    Acquired,
    Published,
    EpochTransferred,
    Exclusive,
    Closed,
}

/// Lives OUTSIDE both catch boundaries. Cleanup never consumes this context.
pub(super) struct SupervisorState {
    pub(super) export: Option<crate::observation_pipeline::continuation_export::Worker>,
    pub(super) root: PathBuf,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    pub(super) running: Arc<AtomicBool>,
    pub(super) published: Arc<RwLock<LinkedRecorderSnapshot>>,
    pub(super) authority: CaptureBindingAuthority,
    pub(super) faulted: Arc<AtomicBool>,
    pub(super) recorder: Option<Arc<ObservationRecorderSet>>,
    pub(super) epoch_handoff: Option<Arc<ObservationRecorderSet>>,
    pub(super) seal: Option<crate::observation_pipeline::open_interest_audit::FinalizationPermit>,
    pub(super) exclusive: Option<ObservationRecorderSet>,
    pub(super) active_capture: Option<BaseCaptureRunId>,
    pub(super) failed_capture: Option<BaseCaptureRunId>,
    pub(super) retiring: Option<LinkedRecorderState>,
    pub(super) epoch_retired: bool,
    pub(super) epoch_failure_reported: bool,
    pub(super) health_reported: bool,
    pub(super) close_reported: bool,
    pub(super) publication_failure_reported: bool,
    pub(super) disposal_failed: bool,
    pub(super) panic: Option<ManuallyDrop<Box<dyn Any + Send>>>,
    pub(super) failures: FailureSummary,
    pub(super) failure_receipt: Option<Arc<crate::observation_pipeline::completion::JoinReceipt>>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn supervise(
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    running: Arc<AtomicBool>,
    state: Arc<RwLock<LinkedRecorderSnapshot>>,
    capture_authority: CaptureBindingAuthority,
    faulted: Arc<AtomicBool>,
    failure_receipt: Option<Arc<crate::observation_pipeline::completion::JoinReceipt>>,
    export: Option<Arc<crate::observation_pipeline::continuation_export::Control>>,
) -> Result<(), String> {
    let mut retained = SupervisorState {
        export: export.map(crate::observation_pipeline::continuation_export::Worker::new),
        root,
        settings,
        base_status,
        running,
        published: state,
        authority: capture_authority,
        faulted,
        recorder: None,
        epoch_handoff: None,
        seal: None,
        exclusive: None,
        active_capture: None,
        failed_capture: None,
        retiring: None,
        epoch_retired: false,
        epoch_failure_reported: false,
        health_reported: false,
        close_reported: false,
        publication_failure_reported: false,
        disposal_failed: false,
        panic: None,
        failures: FailureSummary::default(),
        failure_receipt,
    };
    if let Some(export) = retained.export.as_ref() {
        export.initialized(&retained.running);
    }
    drive(&mut retained, &mut |_| {});
    retained.failures.finish()
}

pub(super) fn drive(retained: &mut SupervisorState, observe: &mut impl FnMut(RecoveryPoint)) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| retained.run(observe))) {
        retained.recover_panic(payload, "linked recorder supervisor loop panicked");
    }
    retained.retiring = Some(LinkedRecorderState::RecorderUnavailable);
    loop {
        // A secondary opaque panic is quarantined once; never automatically
        // retry arbitrary destruction or unwind the retained owning context.
        if !retained.disposal_failed {
            match catch_unwind(AssertUnwindSafe(|| retained.retire_step(observe))) {
                Ok(true) => return,
                Ok(false) => {}
                Err(payload) => retained.recover_panic(payload, "linked recorder cleanup panicked"),
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
}

impl SupervisorState {
    fn run(&mut self, observe: &mut impl FnMut(RecoveryPoint)) {
        let mut last_probe = Instant::now() - Duration::from_millis(100);
        let mut last_family_retry = last_probe;
        while self.running.load(Ordering::Acquire) && !self.faulted.load(Ordering::Acquire) {
            if self.retiring.is_some() {
                if self.retire_step(observe) {
                    // A queued B cannot supersede a newer C observed while A
                    // was retiring. Re-probe after cleanup, not before it.
                    last_probe = Instant::now() - Duration::from_millis(100);
                }
            } else {
                if last_probe.elapsed() >= Duration::from_millis(10) {
                    if let Ok(probe) = probe_base_capture(&self.settings, self.base_status.as_ref())
                    {
                        self.reconcile(probe, observe);
                    }
                    last_probe = Instant::now();
                }
                if self.retiring.is_none() && self.recorder.is_some() {
                    self.refresh_family(&mut last_family_retry);
                    self.export_tick();
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn reconcile(&mut self, probe: BaseCaptureProbe, observe: &mut impl FnMut(RecoveryPoint)) {
        let desired = match probe {
            BaseCaptureProbe::Contended => return,
            BaseCaptureProbe::Unavailable => None,
            BaseCaptureProbe::Ready(id) => Some(id),
        };
        if self.active_capture.is_some() && self.active_capture != desired {
            self.retiring = Some(LinkedRecorderState::BaseCaptureUnavailable);
            return;
        }
        let Some(desired) = desired else {
            self.failed_capture = None;
            self.publish(LinkedRecorderState::BaseCaptureUnavailable, true);
            return;
        };
        if self.recorder.is_some() || self.failed_capture.as_ref() == Some(&desired) {
            return;
        }
        match start_linked_recorder(&self.root, &self.settings, desired.clone()) {
            Ok(value) => {
                // Ownership precedes health inspection, authority publication,
                // observation hooks and every potentially unwinding operation.
                self.recorder = Some(Arc::new(value));
                #[cfg(all(test, unix))]
                super::super::linked_recorder::blocked_spec::publish_live(
                    self.recorder.as_ref().unwrap(),
                );
                self.active_capture = Some(desired);
                observe(RecoveryPoint::Acquired);
                self.failures.record(capture_health(
                    self.recorder.as_ref().unwrap(),
                    &self.settings,
                ));
                if !self.authority.publish(self.recorder.clone()) {
                    self.fail("linked recorder epoch generation exhausted");
                    return;
                }
                let linked_state = if self
                    .settings
                    .candidate()
                    .observation_policy
                    .historical_open_interest_sampler
                {
                    state_for_status(
                        &self
                            .recorder
                            .as_ref()
                            .unwrap()
                            .status(ObservationFamily::HistoricalOpenInterest),
                    )
                } else {
                    LinkedRecorderState::Ready
                };
                self.publish(linked_state, false);
                self.export_ready();
                observe(RecoveryPoint::Published);
            }
            Err(reason) => {
                self.failures.record(Err(format!(
                    "capture {desired}: recorder start failed: {reason}"
                )));
                self.failed_capture = Some(desired);
                self.publish(LinkedRecorderState::RecorderStartFailed, true);
            }
        }
    }

    fn refresh_family(&mut self, last_retry: &mut Instant) {
        let active = self.recorder.as_ref().unwrap();
        if !self
            .settings
            .candidate()
            .observation_policy
            .historical_open_interest_sampler
        {
            self.publish(LinkedRecorderState::Ready, false);
            return;
        }
        let mut status = active.status(ObservationFamily::HistoricalOpenInterest);
        if status.lifecycle == ObservationRecorderLifecycle::NeverStarted
            && last_retry.elapsed() >= Duration::from_millis(100)
        {
            let _ = active.try_start_missing_family(ObservationFamily::HistoricalOpenInterest);
            status = active.status(ObservationFamily::HistoricalOpenInterest);
            *last_retry = Instant::now();
        }
        if status.lifecycle == ObservationRecorderLifecycle::Terminal {
            self.failed_capture = self.active_capture.clone();
            self.retiring = Some(LinkedRecorderState::RecorderUnavailable);
        } else {
            self.publish(state_for_status(&status), false);
        }
    }
}

fn state_for_status(status: &v2_market_dataset::ObservationRecorderStatus) -> LinkedRecorderState {
    match status.lifecycle {
        ObservationRecorderLifecycle::NeverStarted | ObservationRecorderLifecycle::Starting => {
            LinkedRecorderState::RecorderStartFailed
        }
        ObservationRecorderLifecycle::Terminal => LinkedRecorderState::RecorderUnavailable,
        ObservationRecorderLifecycle::Running
            if status.drops > 0 || status.lineage_overflow > 0 =>
        {
            LinkedRecorderState::RecorderSaturated
        }
        ObservationRecorderLifecycle::Running => LinkedRecorderState::Ready,
    }
}
