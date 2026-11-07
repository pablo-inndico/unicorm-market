//! TEST-only original queued capture gate; no production/native authority.
use super::*;
use crate::observation_pipeline::owner::continuation::custody_support::Record;
use std::sync::{TryLockError, Weak};

#[derive(Default)]
struct Slot {
    owner: Weak<Control>,
    record: Option<Arc<Record>>,
    used: bool,
    recorded: bool,
}
#[derive(Default)]
pub(super) struct Probe {
    enabled: AtomicBool,
    held: AtomicBool,
    fault: AtomicBool,
    slot: Mutex<Slot>,
}
pub(super) enum Read {
    Ready(Option<Arc<Record>>),
    Contended,
    Poisoned,
}
pub(super) struct Gate {
    owner: Arc<Control>,
}
impl Drop for Gate {
    fn drop(&mut self) {
        self.owner.queued_probe.held.store(false, Ordering::Release);
    }
}
impl Probe {
    pub(super) fn held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }
    pub(super) fn faulted(&self) -> bool {
        self.fault.load(Ordering::Acquire)
    }
    pub(super) fn hold(&self, owner: Arc<Control>) -> Result<Gate, Arc<Control>> {
        let accepted = (|| {
            let meta = owner.lock()?;
            if !std::ptr::eq(self, &owner.queued_probe)
                || !owner.is_live()
                || owner.has_ownership()
                || meta.active.is_some()
                || meta.queued.is_some()
                || meta.quarantined
                || !matches!(meta.status.phase, Phase::Idle | Phase::Requested)
                || self.faulted()
            {
                return None;
            }
            let mut slot = self.slot.try_lock().ok()?;
            if slot.used {
                return None;
            }
            slot.used = true;
            slot.owner = Arc::downgrade(&owner);
            self.held.store(true, Ordering::Release);
            self.enabled.store(true, Ordering::Release);
            Some(())
        })();
        if accepted.is_some() {
            Ok(Gate { owner })
        } else {
            Err(owner)
        }
    }
    pub(super) fn capture(&self, capture: &mut ParentCapture) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        let accepted = (|| {
            let mut slot = self.slot.try_lock().ok()?;
            if !slot.used || slot.recorded {
                return None;
            }
            slot.recorded = true;
            let owner = slot.owner.upgrade()?;
            slot.record = Some(capture.watch_destruction_for_test(&owner).ok()?);
            Some(())
        })();
        if accepted.is_none() {
            self.fault.store(true, Ordering::Release);
        }
    }
    pub(super) fn read(&self) -> Read {
        match self.slot.try_lock() {
            Ok(slot) => Read::Ready(slot.record.clone()),
            Err(TryLockError::WouldBlock) => Read::Contended,
            Err(TryLockError::Poisoned(_)) => {
                self.fault.store(true, Ordering::Release);
                Read::Poisoned
            }
        }
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::observation_pipeline::owner::continuation::control_spec::{Fixture, with_owner};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    fn idle(f: &Fixture) -> Arc<Control> {
        let (c, _, intent) = super::super::spec::component_control(
            f.settings().clone(),
            &f.capture_id(),
            f.running(),
        );
        assert!(c.released(intent.serial));
        c.state.lock().unwrap().status.phase = Phase::Requested;
        c
    }
    fn arm(c: &Arc<Control>) -> Gate {
        c.queued_probe
            .hold(c.clone())
            .unwrap_or_else(|_| panic!("fresh actual probe refused"))
    }
    fn queue(c: &Arc<Control>, f: &Fixture) {
        c.capture(f.running(), |_| Ok(Some(f.capture())));
    }
    fn record(c: &Control) -> Arc<Record> {
        match c.queued_probe.read() {
            Read::Ready(Some(record)) => record,
            _ => panic!("original marker unavailable"),
        }
    }
    fn dispose(c: &Control) {
        let q = c.take().expect("original queued resource unavailable");
        let serial = q.intent.serial;
        drop(q);
        assert!(c.released(serial));
    }
    #[test]
    fn queued_probe_disabled_keeps_original_capture_unarmed_and_take_available() {
        with_owner("queued-probe-disabled", |f| {
            let c = idle(f);
            queue(&c, f);
            assert!(!c.queued_probe.held() && !c.queued_probe.faulted());
            assert!(matches!(c.queued_probe.read(), Read::Ready(None)));
            assert!(
                c.state
                    .lock()
                    .unwrap()
                    .queued
                    .as_ref()
                    .unwrap()
                    .capture
                    .as_ref()
                    .unwrap()
                    .destruction_record_for_test()
                    .is_none()
            );
            dispose(&c);
        });
    }
    #[test]
    fn queued_probe_hold_preserves_same_box_until_release_and_cannot_rearm() {
        with_owner("queued-probe-box", |f| {
            let c = idle(f);
            let gate = arm(&c);
            queue(&c, f);
            let marker = record(&c);
            let address = {
                let s = c.state.lock().unwrap();
                s.queued.as_ref().unwrap().capture.as_deref().unwrap() as *const ParentCapture
            };
            assert!(c.take().is_none());
            assert_eq!(marker.observe().count, 0);
            assert!(c.queued_probe.hold(c.clone()).is_err());
            assert!(c.queued_probe.held());
            drop(gate);
            let queued = c.take().unwrap();
            let capture = queued.capture.as_deref().unwrap();
            assert_eq!(capture as *const ParentCapture, address);
            assert!(Arc::ptr_eq(
                capture.destruction_record_for_test().unwrap(),
                &marker
            ));
            assert!(Arc::ptr_eq(&capture.as_ref().settings, f.settings()));
            let serial = queued.intent.serial;
            drop(queued);
            assert_eq!(marker.observe().count, 1);
            assert!(marker.observe().claim_held);
            c.released(serial);
            assert!(c.queued_probe.hold(c.clone()).is_err());
            assert!(!c.queued_probe.held() && !c.queued_probe.faulted());
        });
    }
    #[test]
    fn queued_probe_arm_refusal_is_owning_and_gate_unwind_releases_only_hold() {
        with_owner("queued-probe-refusal", |f| {
            let c = idle(f);
            let other = idle(f);
            let refused = other.queued_probe.hold(c.clone()).err().unwrap();
            assert!(Arc::ptr_eq(&refused, &c));
            let meta = c.state.lock().unwrap();
            assert!(c.queued_probe.hold(c.clone()).is_err());
            drop(meta);
            let slot = c.queued_probe.slot.lock().unwrap();
            assert!(c.queued_probe.hold(c.clone()).is_err());
            drop(slot);
            c.active.store(true, Ordering::Release);
            assert!(c.queued_probe.hold(c.clone()).is_err());
            c.active.store(false, Ordering::Release);
            assert!(!c.queued_probe.held());
            let gate = arm(&c);
            assert!(
                catch_unwind(AssertUnwindSafe(move || {
                    let _retained = gate;
                    panic!("controlled queued gate unwind");
                }))
                .is_err()
            );
            assert!(!c.queued_probe.held());
            assert!(c.queued_probe.hold(c.clone()).is_err());
        });
    }
    #[test]
    fn queued_probe_marker_refusal_latches_fault_without_preventing_enqueue() {
        with_owner("queued-probe-marker-refusal", |f| {
            let c = idle(f);
            let gate = arm(&c);
            let held = c.queued_probe.slot.lock().unwrap();
            assert!(matches!(c.queued_probe.read(), Read::Contended));
            queue(&c, f);
            assert!(c.queued_probe.faulted());
            assert!(
                c.state
                    .lock()
                    .unwrap()
                    .queued
                    .as_ref()
                    .unwrap()
                    .capture
                    .is_some()
            );
            drop(held);
            drop(gate);
            dispose(&c);
            assert!(c.queued_probe.faulted());
            assert!(c.queued_probe.hold(c.clone()).is_err());
        });
    }
    #[test]
    fn queued_probe_consumed_record_does_not_reopen_original_marker() {
        with_owner("queued-probe-consumed", |f| {
            let c = idle(f);
            let gate = arm(&c);
            queue(&c, f);
            let marker = record(&c);
            c.queued_probe.slot.lock().unwrap().record.take();
            let mut second = f.capture();
            c.queued_probe.capture(&mut second);
            assert!(c.queued_probe.faulted());
            assert!(second.destruction_record_for_test().is_none());
            assert_eq!(marker.observe().count, 0);
            drop(second);
            drop(gate);
            dispose(&c);
            assert_eq!(marker.observe().count, 1);
        });
    }
    #[test]
    fn queued_probe_poison_is_fatal_and_sticky_without_clear() {
        with_owner("queued-probe-poison", |f| {
            let c = idle(f);
            assert!(
                catch_unwind(AssertUnwindSafe(|| {
                    let _held = c.queued_probe.slot.lock().unwrap();
                    panic!("controlled probe metadata poison");
                }))
                .is_err()
            );
            assert!(matches!(c.queued_probe.read(), Read::Poisoned));
            assert!(c.queued_probe.faulted());
            assert!(c.queued_probe.hold(c.clone()).is_err());
            assert!(!c.queued_probe.held());
        });
    }
}
