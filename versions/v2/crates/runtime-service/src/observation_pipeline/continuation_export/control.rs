use super::*;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{MutexGuard, OnceLock, TryLockError},
    time::Duration,
};
pub(in crate::observation_pipeline) struct Control {
    pub(super) child: OnceLock<Arc<AtomicBool>>,
    stopped: AtomicBool,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) base: Option<Arc<std::sync::RwLock<DatasetRecorderStatus>>>,
    pub(super) receipt: Arc<JoinReceipt>,
    pub(super) cancel: Cancel,
    pub(super) active: AtomicBool,
    pub(super) uncertain: AtomicBool,
    pub(super) state: Mutex<Meta>,
    pub(super) anchor_len: usize,
    #[cfg(test)]
    pub(super) rejection: super::native_support::RejectionOracle,
    #[cfg(test)]
    pub(super) queued_probe: super::queued_support::Probe,
    #[cfg(all(test, unix))]
    file: Mutex<Option<std::fs::File>>,
    #[cfg(all(test, unix))]
    pub(super) after_write: Mutex<Option<Panic>>,
}
impl Control {
    pub(in crate::observation_pipeline) fn new(
        settings: SharedSettingsSnapshot,
        base: Option<Arc<std::sync::RwLock<DatasetRecorderStatus>>>,
        receipt: Arc<JoinReceipt>,
        anchor_len: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            child: OnceLock::new(),
            stopped: AtomicBool::new(false),
            state: Mutex::new(Meta {
                desired: None,
                ready: None,
                queued: None,
                active: None,
                status: Status::idle(settings.clone()),
                parent_probe: Instant::now() - Duration::from_millis(10),
                quarantined: false,
                completed_parent: None,
                terminal: None,
            }),
            settings,
            base,
            receipt,
            cancel: Cancel {
                epoch: Arc::new(Epoch {
                    generation: AtomicU64::new(0),
                    alive: AtomicBool::new(false),
                }),
            },
            active: AtomicBool::new(false),
            uncertain: AtomicBool::new(false),
            anchor_len,
            #[cfg(test)]
            rejection: super::native_support::RejectionOracle::new(),
            #[cfg(test)]
            queued_probe: super::queued_support::Probe::default(),
            #[cfg(all(test, unix))]
            file: Mutex::new(None),
            #[cfg(all(test, unix))]
            after_write: Mutex::new(None),
        })
    }
    pub(super) fn lock(&self) -> Option<MutexGuard<'_, Meta>> {
        match self.state.try_lock() {
            Ok(s) => Some(s),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(_)) => {
                self.uncertain.store(true, Ordering::Release);
                self.cancel.stop();
                None
            }
        }
    }
    pub(super) fn initialized(&self, child: &Arc<AtomicBool>) {
        if self.child.set(child.clone()).is_err() {
            if !self
                .child
                .get()
                .is_some_and(|bound| Arc::ptr_eq(bound, child))
            {
                self.uncertain.store(true, Ordering::Release);
                self.stop();
            }
            return;
        }
        if self.stopped.load(Ordering::SeqCst)
            || self.uncertain.load(Ordering::Acquire)
            || !child.load(Ordering::Acquire)
        {
            self.stop();
            return;
        }
        self.cancel.epoch.alive.store(true, Ordering::SeqCst);
        // Stop owns irreversible authority even if it races this cold initializer.
        if self.stopped.load(Ordering::SeqCst) || !child.load(Ordering::Acquire) {
            self.stop();
        }
    }
    /// Cold TEST setup only: pending initialization is not terminal or joined.
    #[cfg(test)]
    pub(super) fn terminal_for_test(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
            || self.uncertain.load(Ordering::Acquire)
            || self.receipt.read().is_some()
            || self.receipt.failure().has_failure()
            || self
                .child
                .get()
                .is_some_and(|child| !child.load(Ordering::Acquire))
    }
    pub(in crate::observation_pipeline) fn is_live(&self) -> bool {
        let candidate = !self.stopped.load(Ordering::SeqCst)
            && self
                .child
                .get()
                .is_some_and(|child| child.load(Ordering::Acquire))
            && self.cancel.epoch.alive.load(Ordering::SeqCst)
            && self.receipt.read().is_none()
            && !self.receipt.failure().has_failure()
            && !self.uncertain.load(Ordering::Acquire);
        self.finish_liveness_read(candidate)
    }
    pub(super) fn finish_liveness_read(&self, candidate: bool) -> bool {
        candidate
            && !self.stopped.load(Ordering::SeqCst)
            && self
                .child
                .get()
                .is_some_and(|child| child.load(Ordering::Acquire))
    }
    pub(in crate::observation_pipeline) fn cancel(&self) {
        self.cancel.invalidate();
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub(in crate::observation_pipeline) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.cancel.stop();
    }
    pub(in crate::observation_pipeline) fn has_ownership(&self) -> bool {
        self.active.load(Ordering::Acquire) || self.uncertain.load(Ordering::Acquire)
    }
    /// One guard covers claim/construction/submission. The sole caller is the
    /// parent's pure, bounded capture seam; no I/O or external callback here.
    pub(in crate::observation_pipeline) fn capture(
        &self,
        parent: Arc<AtomicBool>,
        construct: impl FnOnce(&Intent) -> Result<Option<ParentCapture>, &'static str>,
    ) {
        let Some(mut s) = self.lock() else { return };
        if !self.is_live()
            || !parent.load(Ordering::Acquire)
            || self.active.load(Ordering::Acquire)
            || s.quarantined
            || s.status.phase != Phase::Requested
        {
            return;
        }
        let Some(intent) = s.desired.clone() else {
            return;
        };
        if !self.cancel.valid(intent.serial) || s.ready.as_deref() != Some(intent.capture.as_ref())
        {
            return;
        }
        self.active.store(true, Ordering::Release);
        s.active = Some(Light {
            serial: intent.serial,
            parent: parent.clone(),
        });
        s.status.phase = Phase::Capturing;
        // Conservative bound begins BEFORE the existing cursor constructor;
        // it cannot extend that cursor's original two-second expiry.
        let deadline = Instant::now() + Duration::from_secs(2);
        let result = catch_unwind(AssertUnwindSafe(|| construct(&intent)));
        match result {
            Ok(Ok(Some(capture))) => {
                #[cfg(test)]
                let capture = {
                    let mut capture = capture;
                    self.queued_probe.capture(&mut capture);
                    capture
                };
                s.status.fence = Some(capture.as_ref().fence);
                s.queued = Some(Queued {
                    intent,
                    capture: Some(Box::new(capture)),
                    panic: None,
                    parent,
                    deadline,
                });
                s.status.phase = Phase::Queued;
            }
            Err(panic) => {
                s.quarantined = true;
                s.status.phase = Phase::Quarantined;
                s.queued = Some(Queued {
                    intent,
                    capture: None,
                    panic: Some(ManuallyDrop::new(panic)),
                    parent,
                    deadline,
                });
            }
            other => {
                if let Ok(Err(reason)) = other {
                    status::retain_terminal(
                        &mut s,
                        &Arc::new(TerminalOutcome {
                            intent,
                            failure: BoundedFailure::new(reason),
                            quarantined: false,
                            fence: None,
                            path: None,
                        }),
                    );
                } else {
                    s.status.phase = Phase::Requested;
                }
                s.active = None;
                self.active.store(false, Ordering::Release);
            }
        }
    }
    pub(super) fn take(&self) -> Option<Queued> {
        #[cfg(not(test))]
        {
            self.lock()?.queued.take()
        }
        #[cfg(test)]
        {
            let mut state = self.lock()?;
            if self.queued_probe.held() {
                return None;
            }
            state.queued.take()
        }
    }
    #[cfg(all(test, unix))]
    pub(in crate::observation_pipeline) fn install_file_for_test(
        &self,
        file: std::fs::File,
    ) -> Result<(), std::fs::File> {
        let Ok(mut slot) = self.file.try_lock() else {
            return Err(file);
        };
        if slot.is_some() || self.active.load(Ordering::Acquire) {
            return Err(file);
        }
        *slot = Some(file);
        Ok(())
    }
    #[cfg(all(test, unix))]
    pub(super) fn take_file_for_test(&self) -> Result<Option<std::fs::File>, ()> {
        self.file
            .try_lock()
            .map(|mut slot| slot.take())
            .map_err(|_| ())
    }
    /// Only the actor calls this after actual destruction, never cancellation.
    pub(super) fn released(&self, serial: u64) -> bool {
        let Some(mut s) = self.lock() else {
            return false;
        };
        if s.active.as_ref().is_some_and(|v| v.serial == serial) {
            s.active = None;
            self.active.store(false, Ordering::Release);
            if s.desired.as_ref().is_some_and(|v| v.serial != serial) {
                s.status.phase = Phase::Requested;
            }
        }
        true
    }
}
