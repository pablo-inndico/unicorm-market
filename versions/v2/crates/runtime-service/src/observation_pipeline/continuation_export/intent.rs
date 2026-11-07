use super::*;
use crate::observation_pipeline::linked_recorder::{BaseCaptureProbe, probe_base_capture};
use std::time::Duration;

pub(in crate::observation_pipeline) struct Intent {
    pub serial: u64,
    pub capture: Arc<BaseCaptureRunId>,
    pub settings: SharedSettingsSnapshot,
}

impl Control {
    pub(super) fn matches_base(
        &self,
        base: &DatasetRecorderStatus,
        capture: &BaseCaptureRunId,
    ) -> bool {
        base.source_revision == self.settings.revision()
            && base.source_fingerprint == self.settings.fingerprint()
            && base.capture_run_id == capture.as_str()
            && base.last_error.is_none()
    }
    fn guarded_probe<T>(&self, observe: impl FnOnce(BaseCaptureProbe) -> T) -> T {
        let Some(base) = self.base.as_ref() else {
            return observe(BaseCaptureProbe::Unavailable);
        };
        let Ok(guard) = base.try_read() else {
            return observe(BaseCaptureProbe::Contended);
        };
        if guard.capture_run_id.len() > 128 {
            return observe(BaseCaptureProbe::Unavailable);
        }
        let result = probe_base_capture(&self.settings, self.base.as_ref())
            .unwrap_or(BaseCaptureProbe::Unavailable);
        // Hold source identity stable through the metadata update as well.
        let observed = observe(result);
        drop(guard);
        observed
    }
    pub(super) fn probe(&self) -> BaseCaptureProbe {
        self.guarded_probe(|probe| probe)
    }
    pub(in crate::observation_pipeline) fn observe_parent(&self) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        let Some(mut s) = self.lock() else { return };
        if s.parent_probe.elapsed() < Duration::from_millis(10) {
            return;
        }
        s.parent_probe = Instant::now();
        // Keep the first guard through reconciliation: status/progress readers
        // cannot turn an unchanged Ready observation into cancellation.
        self.guarded_probe(|probe| match probe {
            BaseCaptureProbe::Contended => {}
            BaseCaptureProbe::Unavailable => self.set_desired(&mut s, None),
            BaseCaptureProbe::Ready(id) => self.set_desired(&mut s, Some(Arc::new(id))),
        });
    }
    fn set_desired(&self, s: &mut Meta, capture: Option<Arc<BaseCaptureRunId>>) {
        if s.desired.as_ref().map(|i| i.capture.as_ref()) == capture.as_deref()
            && s.desired
                .as_ref()
                .is_none_or(|i| i.serial == self.cancel.generation())
        {
            return;
        }
        self.cancel.invalidate();
        let serial = self.cancel.generation();
        s.completed_parent = None;
        s.desired = capture.map(|capture| {
            Arc::new(Intent {
                serial,
                capture,
                settings: self.settings.clone(),
            })
        });
        if let Some(intent) = s.desired.as_ref() {
            let mut status = Status::idle(self.settings.clone());
            status.serial = intent.serial;
            status.capture = Some(intent.capture.clone());
            status.phase = if s.active.is_some() {
                Phase::CancelRequested
            } else {
                Phase::Requested
            };
            s.status = status;
        } else {
            s.status.phase = Phase::CancelRequested;
        }
    }
    fn observe_unavailable(&self) {
        let Some(mut s) = self.lock() else {
            self.cancel.invalidate();
            return;
        };
        self.set_desired(&mut s, None);
    }
    pub(super) fn ready(&self, capture: &BaseCaptureRunId) {
        {
            let Some(s) = self.lock() else { return };
            if s.ready.as_deref() == Some(capture)
                && s.desired.as_ref().is_some_and(|i| {
                    i.capture.as_ref() == capture && i.serial == self.cancel.generation()
                })
            {
                return;
            }
        }
        self.guarded_probe(|probe| match probe {
            BaseCaptureProbe::Ready(id) => {
                let current = Arc::new(id);
                let Some(mut s) = self.lock() else { return };
                self.set_desired(&mut s, Some(current.clone()));
                // One guard: no unacknowledged second-lock handoff gap.
                if current.as_ref() == capture {
                    s.ready = Some(current);
                }
            }
            BaseCaptureProbe::Unavailable => self.observe_unavailable(),
            BaseCaptureProbe::Contended => {}
        });
    }
    pub(super) fn unready(&self) -> bool {
        self.cancel.invalidate();
        let Some(mut s) = self.lock() else {
            return false;
        };
        s.ready = None;
        true
    }
}

#[cfg(test)]
mod metadata_spec {
    use super::*;

    fn fixture() -> (
        Arc<Control>,
        Arc<std::sync::RwLock<DatasetRecorderStatus>>,
        Arc<Intent>,
    ) {
        let settings = v2_runtime_core::SettingsPort::new()
            .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let capture = BaseCaptureRunId::new("capture-a").unwrap();
        let parent = Arc::new(AtomicBool::new(true));
        let (control, base, intent) =
            super::super::spec::component_control(settings.clone(), &capture, parent);
        assert!(Arc::ptr_eq(&intent.settings, &settings));
        (control, base, intent)
    }
    fn due(control: &Control) {
        control.state.lock().unwrap().parent_probe = Instant::now() - Duration::from_millis(10);
    }
    fn retained(control: &Control, original: &Intent) {
        let state = control.state.lock().unwrap();
        let active = state.active.as_ref().unwrap();
        assert_eq!(active.serial, original.serial);
        assert!(active.parent.load(Ordering::Acquire));
        assert!(Arc::ptr_eq(&control.settings, &original.settings));
        assert!(control.has_ownership() && control.is_live());
    }

    #[test]
    fn parent_refusal_defers_then_reconciles_same_changed_or_unavailable_base() {
        for (name, changed) in [("capture-a", false), ("capture-c", true), ("", true)] {
            let (control, base, original) = fixture();
            base.write().unwrap().capture_run_id = name.into();
            due(&control);
            let before = control.cancel.generation();
            let held = control.state.lock().unwrap();
            control.observe_parent();
            let deferred = control.cancel.generation();
            drop(held);
            control.observe_parent();
            let after = control.cancel.generation();
            assert_eq!(
                deferred, before,
                "first-lock refusal must defer observation"
            );
            assert_eq!(after, before + u64::from(changed));
            assert_eq!(control.cancel.valid(original.serial), !changed);
            let desired = control.state.lock().unwrap().desired.clone();
            assert_eq!(
                desired.as_ref().map(|i| i.capture.as_str()),
                (!name.is_empty()).then_some(name)
            );
            retained(&control, &original);
        }
    }

    #[test]
    fn a_to_c_to_a_uses_fresh_serials_without_releasing_original_capture() {
        let (control, base, original) = fixture();
        let mut previous = original.clone();
        for name in ["capture-c", "capture-a"] {
            base.write().unwrap().capture_run_id = name.into();
            due(&control);
            control.observe_parent();
            let next = control.state.lock().unwrap().desired.clone().unwrap();
            assert_eq!(next.capture.as_str(), name);
            assert!(next.serial > previous.serial && control.cancel.valid(next.serial));
            assert!(!control.cancel.valid(previous.serial));
            retained(&control, &original);
            previous = next;
        }
        assert!(
            !control.cancel.valid(original.serial),
            "returning to A revived its old serial"
        );
    }

    #[test]
    fn same_capture_after_explicit_invalidation_requires_a_fresh_serial() {
        let (control, _base, original) = fixture();
        control.cancel();
        let invalidated = control.cancel.generation();
        due(&control);
        control.observe_parent();
        let next = control.state.lock().unwrap().desired.clone().unwrap();
        assert_eq!(next.capture, original.capture);
        assert!(next.serial > invalidated && control.cancel.valid(next.serial));
        assert!(!control.cancel.valid(original.serial));
        retained(&control, &original);
    }

    #[test]
    fn base_contention_defers_then_observes_the_changed_capture() {
        let (control, base, original) = fixture();
        let mut held = base.write().unwrap();
        held.capture_run_id = "capture-c".into();
        due(&control);
        let before = control.cancel.generation();
        control.observe_parent();
        let deferred = control.cancel.generation();
        drop(held);
        due(&control);
        control.observe_parent();
        assert_eq!(deferred, before);
        assert!(!control.cancel.valid(original.serial));
        assert_eq!(
            control
                .state
                .lock()
                .unwrap()
                .desired
                .as_ref()
                .unwrap()
                .capture
                .as_str(),
            "capture-c"
        );
        retained(&control, &original);
    }

    #[test]
    fn unavailable_helper_refusal_still_invalidates_without_teardown() {
        let (control, _base, original) = fixture();
        let before = control.cancel.generation();
        let held = control.state.lock().unwrap();
        control.observe_unavailable();
        let after = control.cancel.generation();
        drop(held);
        assert_eq!(after, before + 1);
        assert!(!control.cancel.valid(original.serial));
        retained(&control, &original);
    }
}
