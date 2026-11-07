//! Real manually owned capture/session components; no native-export receipt proof.
use super::*;
use crate::observation_pipeline::owner::continuation::{
    control_spec::{Fixture, with_owner},
    custody_support::Record,
};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::RwLock,
};
use v2_market_observation::continuation::ProcessingFence;

struct Case {
    control: Arc<Control>,
    base: Arc<RwLock<DatasetRecorderStatus>>,
    worker: Option<Worker>,
    original: Arc<Intent>,
    record: Arc<Record>,
    address: usize,
    fence: ProcessingFence,
}
impl Case {
    fn queued(fixture: &mut Fixture) -> Self {
        for sequence in 1..=32 {
            fixture.apply(0, sequence);
        }
        let (control, base, original) = super::spec::component_control(
            fixture.settings().clone(),
            &fixture.capture_id(),
            fixture.running(),
        );
        // Remove only the helper's synthetic claim before actual capture admission.
        assert!(control.released(original.serial));
        control.state.lock().unwrap().status.phase = Phase::Requested;
        let mut record = None;
        control.capture(fixture.running(), |intent| {
            assert!(Arc::ptr_eq(&intent.settings, fixture.settings()));
            let mut capture = fixture.capture();
            assert!(capture.destruction_record_for_test().is_none());
            let armed = capture.watch_destruction_for_test(&control).unwrap();
            assert!(capture.watch_destruction_for_test(&control).is_err());
            assert!(Arc::ptr_eq(
                capture.destruction_record_for_test().unwrap(),
                &armed
            ));
            record = Some(armed);
            Ok(Some(capture))
        });
        let (address, fence) = {
            let state = control.state.lock().unwrap();
            let capture = state.queued.as_ref().unwrap().capture.as_deref().unwrap();
            assert_eq!(state.active.as_ref().unwrap().serial, original.serial);
            (
                capture as *const ParentCapture as usize,
                capture.as_ref().fence,
            )
        };
        Self {
            worker: Some(Worker::new(control.clone())),
            control,
            base,
            original,
            record: record.unwrap(),
            address,
            fence,
        }
    }
    fn retained(&self) {
        let state = self.control.state.lock().unwrap();
        assert_eq!(state.active.as_ref().unwrap().serial, self.original.serial);
        if let Some(queued) = state.queued.as_ref() {
            let capture = queued.capture.as_deref().unwrap();
            assert!(Arc::ptr_eq(&queued.intent, &self.original));
            assert_eq!(capture as *const ParentCapture as usize, self.address);
            assert_eq!(capture.as_ref().fence, self.fence);
            assert!(Arc::ptr_eq(
                &capture.as_ref().settings,
                &self.control.settings
            ));
            assert!(Arc::ptr_eq(
                capture.destruction_record_for_test().unwrap(),
                &self.record
            ));
        }
        assert!(!self.control.uncertain.load(Ordering::Acquire));
        assert!(self.control.has_ownership());
        assert_eq!(self.record.observe().count, 0);
    }
    fn running(&mut self, fixture: &Fixture) {
        self.worker.as_mut().unwrap().tick(
            fixture.root(),
            Some(&fixture.capture_id()),
            &AtomicBool::new(true),
        );
        let (capture, writer_open) = self
            .worker
            .as_ref()
            .unwrap()
            .original_capture_for_test()
            .unwrap();
        assert!(
            writer_open,
            "first tick did not actually open CandidateWriter"
        );
        assert_eq!(capture as *const ParentCapture as usize, self.address);
        assert_eq!(capture.as_ref().fence, self.fence);
        assert!(Arc::ptr_eq(&capture.as_ref().settings, fixture.settings()));
        assert!(Arc::ptr_eq(
            capture.destruction_record_for_test().unwrap(),
            &self.record
        ));
        assert!(self.control.state.lock().unwrap().queued.is_none());
        self.retained();
    }
    fn desired_c(&self, fixture: &Fixture) {
        self.base.write().unwrap().capture_run_id = "component-c".into();
        self.control
            .ready(&BaseCaptureRunId::new("component-c").unwrap());
        let state = self.control.state.lock().unwrap();
        assert!(state.desired.as_ref().unwrap().serial > self.original.serial);
        assert_eq!(state.active.as_ref().unwrap().serial, self.original.serial);
        drop(state);
        self.refuse_replacement(fixture);
    }
    fn refuse_replacement(&self, fixture: &Fixture) {
        let calls = Cell::new(0);
        self.control.capture(fixture.running(), |_| {
            calls.set(calls.get() + 1);
            Ok(None)
        });
        assert_eq!(
            calls.get(),
            0,
            "replacement constructed while original claim retained"
        );
    }
    fn retired(&mut self, fixture: &Fixture) {
        assert!(self.worker.as_mut().unwrap().retire(false));
        let observed = self.record.observe();
        assert_eq!(observed.count, 1);
        assert!(observed.control_available && observed.claim_held && !observed.unwinding);
        assert!(!self.control.has_ownership());
        assert!(!self.control.uncertain.load(Ordering::Acquire));
        assert!(self.control.state.lock().unwrap().active.is_none());
        // unready invalidated the generation even on the prior deferred attempt.
        self.control
            .ready(&BaseCaptureRunId::new("component-c").unwrap());
        let current = self.control.state.lock().unwrap().desired.clone().unwrap();
        let calls = Cell::new(0);
        self.control.capture(fixture.running(), |intent| {
            assert!(std::ptr::eq(intent, current.as_ref()));
            assert!(intent.serial > self.original.serial);
            assert_eq!(intent.capture.as_str(), "component-c");
            calls.set(calls.get() + 1);
            Ok(None)
        });
        assert_eq!(calls.get(), 1);
        assert!(!self.control.has_ownership());
        assert!(self.control.state.lock().unwrap().queued.is_none());
        assert!(
            self.control.receipt.read().is_none(),
            "component invented native evidence"
        );
    }
    fn cleanup(&mut self) {
        if let Some(worker) = self.worker.as_mut() {
            assert!(
                worker.retire(true),
                "component cleanup did not confirm resource retirement"
            );
        }
    }
}

#[test]
fn original_queued_capture_retires_before_replacement_admission() {
    with_owner("component-queued-custody", |fixture| {
        let mut case = Case::queued(fixture);
        let proof = catch_unwind(AssertUnwindSafe(|| {
            case.retained();
            case.desired_c(fixture);
            let held = case.control.state.lock().unwrap();
            assert!(!case.worker.as_mut().unwrap().retire(false));
            drop(held);
            case.retained();
            // Fresh recovery-style Worker reaches the ORIGINAL still-queued Box.
            drop(case.worker.take());
            case.worker = Some(Worker::new(case.control.clone()));
            case.retired(fixture);
        }));
        case.cleanup();
        if let Err(payload) = proof {
            resume_unwind(payload);
        }
    });
}

#[test]
fn original_running_capture_retires_before_replacement_admission() {
    with_owner("component-running-custody", |fixture| {
        let mut case = Case::queued(fixture);
        let proof = catch_unwind(AssertUnwindSafe(|| {
            case.running(fixture);
            case.desired_c(fixture);
            let held = case.control.state.lock().unwrap();
            assert!(!case.worker.as_mut().unwrap().retire(false));
            drop(held);
            case.retained();
            case.retired(fixture);
        }));
        case.cleanup();
        if let Err(payload) = proof {
            resume_unwind(payload);
        }
    });
}

#[test]
fn empty_worker_cannot_release_original_running_claim_after_stack_unwind() {
    with_owner("component-lost-running-custody", |fixture| {
        let mut case = Case::queued(fixture);
        let proof = catch_unwind(AssertUnwindSafe(|| {
            case.running(fixture);
            case.desired_c(fixture);
        }));
        if let Err(payload) = proof {
            case.cleanup();
            resume_unwind(payload);
        }
        let original = case.worker.take().unwrap();
        let unwind = catch_unwind(AssertUnwindSafe(move || {
            let _original = original;
            panic!("controlled original Worker stack unwind");
        }));
        assert!(unwind.unwrap_err().is::<&'static str>());
        let observation = case.record.observe();
        assert_eq!(observation.count, 1);
        assert!(observation.control_available && observation.claim_held && observation.unwinding);
        let mut recovery = Worker::new(case.control.clone());
        assert!(
            !recovery.retire(true),
            "new empty Worker fabricated original running cleanup"
        );
        assert!(recovery.original_capture_for_test().is_none());
        assert!(case.control.state.lock().unwrap().queued.is_none());
        assert_eq!(
            case.control
                .state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .serial,
            case.original.serial
        );
        assert!(!case.control.uncertain.load(Ordering::Acquire));
        assert!(case.control.has_ownership());
        assert!(case.control.receipt.read().is_none());
        case.refuse_replacement(fixture);
        // Keep failed retirement/claim intact. with_owner joins its separate actors.
    });
}

#[test]
fn capture_tail_detects_permission_released_before_original_destruction() {
    with_owner("component-early-release-control", |fixture| {
        let mut case = Case::queued(fixture);
        let proof = catch_unwind(AssertUnwindSafe(|| {
            let queued = case.control.take().unwrap();
            assert_eq!(case.record.observe().count, 0);
            assert!(case.control.released(case.original.serial));
            drop(queued);
            let observation = case.record.observe();
            assert_eq!(observation.count, 1);
            assert!(observation.control_available);
            assert!(
                !observation.claim_held,
                "early-release negative control reported success"
            );
            assert!(!observation.unwinding);
        }));
        case.cleanup();
        if let Err(payload) = proof {
            resume_unwind(payload);
        }
    });
}
