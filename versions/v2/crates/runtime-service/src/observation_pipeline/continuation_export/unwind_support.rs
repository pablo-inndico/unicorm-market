//! Cold TEST-only owning handoff; arbitrary payloads never drop under a guard.
use super::*;
use v2_market_dataset::continuation::CandidateWriter;

impl Control {
    pub(super) fn install_after_write_for_test(&self, payload: Panic) -> Result<(), Panic> {
        let Ok(mut slot) = self.after_write.try_lock() else {
            return Err(payload);
        };
        if slot.is_some() || self.active.load(Ordering::Acquire) {
            return Err(payload);
        }
        *slot = Some(payload);
        Ok(())
    }
    fn take_after_write_for_test(&self) -> Result<Option<Panic>, ()> {
        self.after_write
            .try_lock()
            .map(|mut slot| slot.take())
            .map_err(|_| ())
    }
    pub(super) fn prepare_after_write_for_test(&self, writer: &mut CandidateWriter) -> bool {
        match self.take_after_write_for_test() {
            Err(()) => false,
            Ok(None) => true,
            Ok(Some(payload)) => {
                match writer.interrupt_after_write_with_payload_for_test(payload) {
                    Ok(()) => true,
                    // Preserve ownership through the existing Worker catch. An arm
                    // refusal must never dispose an opaque payload under setup locks.
                    Err(payload) => std::panic::resume_unwind(payload),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    struct Marker(Arc<AtomicUsize>);
    impl Drop for Marker {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn control() -> Arc<Control> {
        let settings = v2_runtime_core::SettingsPort::new()
            .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let (receipt, _publisher) = JoinReceipt::pair();
        Control::new(settings, None, receipt, 128)
    }
    fn same(payload: &Panic, count: &Arc<AtomicUsize>) -> bool {
        payload
            .downcast_ref::<Marker>()
            .is_some_and(|v| Arc::ptr_eq(&v.0, count))
    }
    #[test]
    fn handoff_is_empty_by_default_then_transfers_the_exact_payload_once() {
        let c = control();
        assert!(matches!(c.take_after_write_for_test(), Ok(None)));
        let count = Arc::new(AtomicUsize::new(0));
        let armed = c.install_after_write_for_test(Box::new(Marker(count.clone())));
        let accepted = armed.is_ok();
        drop(armed);
        let payload = c.take_after_write_for_test().ok().flatten();
        let identity = payload.as_ref().is_some_and(|p| same(p, &count));
        let empty = matches!(c.take_after_write_for_test(), Ok(None));
        let retained = count.load(Ordering::SeqCst);
        drop(payload);
        drop(c);
        assert!(
            accepted && identity && empty,
            "owning cold handoff lost its one-shot identity"
        );
        assert_eq!(retained, 0, "handoff prematurely disposed the payload");
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn active_armed_and_contended_refusals_return_without_disposal() {
        for mode in ["active", "armed", "contended"] {
            let c = control();
            let first = Arc::new(AtomicUsize::new(0));
            if mode == "armed" {
                assert!(
                    c.install_after_write_for_test(Box::new(Marker(first.clone())))
                        .is_ok()
                );
            }
            c.active.store(mode == "active", Ordering::Release);
            let held = (mode == "contended").then(|| c.after_write.lock().unwrap());
            let count = Arc::new(AtomicUsize::new(0));
            let returned = c
                .install_after_write_for_test(Box::new(Marker(count.clone())))
                .err();
            let identity = returned.as_ref().is_some_and(|p| same(p, &count));
            let before = count.load(Ordering::SeqCst);
            let contended_take = if mode == "contended" {
                c.take_after_write_for_test().is_err()
            } else {
                true
            };
            drop(held);
            let first_payload = c.take_after_write_for_test().ok().flatten();
            let first_retained = first_payload.as_ref().is_some_and(|p| same(p, &first));
            drop(returned);
            drop(first_payload);
            drop(c);
            assert!(
                identity && contended_take,
                "{mode}: refusal lost owning payload or contention"
            );
            assert_eq!(before, 0, "{mode}: payload disposed under guard");
            assert_eq!(first_retained, mode == "armed");
            assert_eq!(count.load(Ordering::SeqCst), 1);
        }
    }
    #[test]
    fn writer_arm_refusal_unwinds_the_taken_payload_into_its_callers_catch() {
        use v2_market_dataset::continuation::{CandidateFrameKind, CandidateScope};
        use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingFence};
        let c = control();
        let root = std::env::temp_dir().join(format!("v2-arm-refusal-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let scope = CandidateScope {
            capture: BaseCaptureRunId::new("arm-refusal").unwrap(),
            fence: ProcessingFence::new(ContinuationInstanceId::new(1, 2).unwrap(), 3),
            admitted_at_us: 4,
            expected_rpi_rows: 0,
        };
        let mut writer = CandidateWriter::open(&root, c.settings.clone(), scope).unwrap();
        writer
            .append_state(CandidateFrameKind::OpenInterestState, &[1])
            .unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        assert!(
            c.install_after_write_for_test(Box::new(Marker(count.clone())))
                .is_ok()
        );
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            c.prepare_after_write_for_test(&mut writer)
        }));
        let identity = caught.as_ref().err().is_some_and(|p| same(p, &count));
        let before = count.load(Ordering::SeqCst);
        drop(caught);
        drop(writer);
        drop(c);
        assert!(identity, "refused arm dropped or changed the taken payload");
        assert_eq!(
            before, 0,
            "refused arm disposed payload before caller cleanup"
        );
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
