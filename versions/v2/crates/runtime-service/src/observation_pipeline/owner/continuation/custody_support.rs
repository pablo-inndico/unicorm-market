//! TEST-only capture-field destruction witness, not File/native/allocator proof.
use super::ParentCapture;
use crate::observation_pipeline::continuation_export::Control;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct Observation {
    pub count: u64,
    pub control_available: bool,
    pub claim_held: bool,
    pub unwinding: bool,
}
#[derive(Default)]
pub(in crate::observation_pipeline) struct Record {
    count: AtomicU64,
    available: AtomicBool,
    claimed: AtomicBool,
    unwinding: AtomicBool,
}
impl Record {
    /// Inspect after synchronous destruction; count publishes the other fields.
    pub(in crate::observation_pipeline) fn observe(&self) -> Observation {
        Observation {
            count: self.count.load(Ordering::Acquire),
            control_available: self.available.load(Ordering::Relaxed),
            claim_held: self.claimed.load(Ordering::Relaxed),
            unwinding: self.unwinding.load(Ordering::Relaxed),
        }
    }
}
pub(super) struct Tail {
    control: Weak<Control>,
    record: Arc<Record>,
}
impl Tail {
    fn new(control: &Arc<Control>) -> Self {
        Self {
            control: Arc::downgrade(control),
            record: Arc::new(Record::default()),
        }
    }
}
impl Drop for Tail {
    fn drop(&mut self) {
        let control = self.control.upgrade();
        self.record
            .available
            .store(control.is_some(), Ordering::Relaxed);
        self.record.claimed.store(
            control.as_ref().is_some_and(|c| c.has_ownership()),
            Ordering::Relaxed,
        );
        self.record
            .unwinding
            .store(std::thread::panicking(), Ordering::Relaxed);
        self.record.count.fetch_add(1, Ordering::Release);
    }
}
impl ParentCapture {
    pub(in crate::observation_pipeline) fn watch_destruction_for_test(
        &mut self,
        control: &Arc<Control>,
    ) -> Result<Arc<Record>, &'static str> {
        if self.tail.is_some() {
            return Err("original capture witness already armed");
        }
        let tail = Tail::new(control);
        let record = tail.record.clone();
        self.tail = Some(tail);
        Ok(record)
    }
    pub(in crate::observation_pipeline) fn destruction_record_for_test(
        &self,
    ) -> Option<&Arc<Record>> {
        self.tail.as_ref().map(|tail| &tail.record)
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::observation_pipeline::completion::JoinReceipt;
    use v2_runtime_core::{SettingsCandidate, SettingsPort};

    fn control() -> Arc<Control> {
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let (receipt, _publisher) = JoinReceipt::pair();
        Control::new(settings, None, receipt, 128)
    }
    #[test]
    fn capture_tail_missing_control_is_distinct_from_early_release() {
        for missing in [false, true] {
            let control = control();
            let tail = Tail::new(&control);
            let record = tail.record.clone();
            assert_eq!(record.observe().count, 0);
            let retained = (!missing).then_some(control);
            drop(tail);
            assert_eq!(
                record.observe(),
                Observation {
                    count: 1,
                    control_available: !missing,
                    claim_held: false,
                    unwinding: false,
                }
            );
            drop(retained);
        }
    }
    #[test]
    fn capture_tail_distinguishes_actual_unwind_from_normal_disposal() {
        let control = control();
        for unwind in [false, true] {
            let tail = Tail::new(&control);
            let record = tail.record.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _retained = tail;
                if unwind {
                    panic!("controlled tail unwind");
                }
            }));
            assert_eq!(result.is_err(), unwind);
            assert_eq!(record.observe().unwinding, unwind);
            assert_eq!(record.observe().count, 1);
        }
    }
}
