use super::{
    CompletedSupervisor, LinkedRecorderSnapshot, LinkedRecorderState, LinkedRecorderSupervisor,
    worker,
};
use crate::observation_pipeline::{
    cleanup::{SlotLease, jobs::JobPolicy},
    completion::{ActorExit, BoundedFailure, RecoveryWitness},
    open_interest_audit::CaptureBindingAuthority,
};
use std::{
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};
use v2_market_dataset::DatasetRecorderStatus;
use v2_runtime_core::SharedSettingsSnapshot;

/// Parent-owned custody for known orphaned publication/epoch resources. This
/// exists only AFTER the root observed the child's actual incomplete join.
/// Reaping these known resources never manufactures the child's missing proof.
pub(in crate::observation_pipeline) struct ExitedSupervisorRecovery {
    state: worker::SupervisorState,
    complete: bool,
}

impl LinkedRecorderSupervisor {
    pub(in crate::observation_pipeline) fn recover_exited(
        &self,
        settings: &SharedSettingsSnapshot,
        authority: &CaptureBindingAuthority,
        retained: &mut Option<ExitedSupervisorRecovery>,
    ) {
        use crate::observation_pipeline::completion::JoinDisposition;
        if !matches!(self.monitor.receipt().read(), Some(JoinDisposition::Joined(exit)) if !exit.cleanup_complete())
        {
            return;
        }
        if retained.is_none() {
            *retained = Some(ExitedSupervisorRecovery {
                complete: false,
                state: worker::SupervisorState {
                    root: PathBuf::new(),
                    settings: settings.clone(),
                    base_status: None,
                    running: Arc::new(AtomicBool::new(false)),
                    published: self.state.clone(),
                    authority: authority.clone(),
                    faulted: self.faulted.clone(),
                    recorder: None,
                    epoch_handoff: None,
                    seal: None,
                    exclusive: None,
                    active_capture: None,
                    failed_capture: None,
                    retiring: Some(LinkedRecorderState::RecorderUnavailable),
                    epoch_retired: false,
                    epoch_failure_reported: false,
                    health_reported: false,
                    close_reported: false,
                    publication_failure_reported: false,
                    disposal_failed: false,
                    panic: None,
                    failures: super::finalization::FailureSummary::default(),
                    failure_receipt: None,
                    export: self.export.as_ref().map(|c| {
                        crate::observation_pipeline::continuation_export::Worker::new(c.clone())
                    }),
                },
            });
            authority.fail_owner(crate::observation_pipeline::lifecycle::enabled_mask(
                settings,
            ));
        }
        let retained = retained.as_mut().unwrap();
        if retained.complete || retained.state.disposal_failed {
            return;
        }
        // Caller retains this capsule outside its catches. No cleanup or
        // arbitrary panic disposal runs on the root scanner.
        match catch_unwind(AssertUnwindSafe(|| retained.state.retire_step(&mut |_| {}))) {
            Ok(complete) => retained.complete = complete,
            Err(payload) => retained
                .state
                .recover_panic(payload, "orphaned recorder recovery panicked"),
        }
    }

    pub(in crate::observation_pipeline) fn start_reserved(
        root: Option<PathBuf>,
        settings: SharedSettingsSnapshot,
        base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
        authority: CaptureBindingAuthority,
        reservation: SlotLease,
    ) -> Self {
        let monitor = reservation.monitor();
        let faulted = Arc::new(AtomicBool::new(false));
        let state = Arc::new(RwLock::new(LinkedRecorderSnapshot {
            recorder: None,
            state: if root.is_some() {
                LinkedRecorderState::BaseCaptureUnavailable
            } else {
                LinkedRecorderState::RecordingDisabled
            },
        }));
        let receipt = monitor.receipt().clone();
        let export = root.as_ref().map(|root| {
            crate::observation_pipeline::continuation_export::Control::new(
                settings.clone(),
                base_status.clone(),
                receipt.clone(),
                root.as_os_str().as_encoded_bytes().len(),
            )
        });
        let worker_export = export.clone();
        let worker_state = state.clone();
        let worker_faulted = faulted.clone();
        let actor = if let Some(root) = root {
            reservation
                .spawn(JobPolicy::Leaf, move |running| {
                    let observed = catch_unwind(AssertUnwindSafe(|| {
                        worker::supervise(
                            root,
                            settings,
                            base_status,
                            running.clone(),
                            worker_state,
                            authority,
                            worker_faulted.clone(),
                            Some(receipt.clone()),
                            worker_export,
                        )
                    }));
                    match observed {
                        Ok(result) => {
                            let result = result.map_err(|reason| BoundedFailure::new(&reason));
                            // supervise returned only after retained cleanup and
                            // explicit/automatic teardown of every owned resource.
                            ActorExit::after_cleanup(
                                result,
                                RecoveryWitness::supervisor(CompletedSupervisor(())),
                            )
                        }
                        Err(payload) => {
                            let reason = BoundedFailure::new(
                                "linked recorder startup or final teardown panicked",
                            );
                            running.store(false, Ordering::Release);
                            worker_faulted.store(true, Ordering::Release);
                            receipt.failure().record(reason);
                            if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
                            {
                                let _quarantined = ManuallyDrop::new(secondary);
                                loop {
                                    std::thread::park();
                                }
                            }
                            // Unknown teardown is NOT a role cleanup proof.
                            ActorExit::incomplete(reason)
                        }
                    }
                })
                .ok()
        } else {
            reservation.cancel(Ok(()));
            None
        };
        Self {
            export,
            faulted,
            state,
            monitor,
            _actor: actor,
        }
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn start(
        root: Option<PathBuf>,
        settings: SharedSettingsSnapshot,
        base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
        authority: CaptureBindingAuthority,
    ) -> Self {
        Self::start_reserved(root, settings, base_status, authority, test_reservation())
    }

    #[cfg(test)]
    pub(super) fn from_test_handle(handle: std::thread::JoinHandle<ActorExit>) -> Self {
        let reservation = test_reservation();
        let monitor = reservation.monitor();
        let actor = reservation.adopt_test_handle(handle);
        Self {
            export: None,
            faulted: Arc::new(AtomicBool::new(false)),
            state: Arc::new(RwLock::new(LinkedRecorderSnapshot {
                recorder: None,
                state: LinkedRecorderState::RecordingDisabled,
            })),
            monitor,
            _actor: Some(actor),
        }
    }
}

#[cfg(test)]
fn test_reservation() -> SlotLease {
    use crate::observation_pipeline::cleanup::CleanupRoot;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if let Ok(root) = CleanupRoot::global()
            && let Some(reservation) = root.reserve_leaf_for_test()
        {
            return reservation;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "isolated supervisor fixture could not reserve a native role"
        );
        std::thread::yield_now();
    }
}
