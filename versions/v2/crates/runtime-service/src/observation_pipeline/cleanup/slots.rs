use super::{
    ActorExit, ActorMonitor, BoundedFailure, JobControl, JoinReceipt, ManagedActor,
    jobs::{Job, JobPolicy},
};
use crate::observation_pipeline::completion::JoinPublisher;
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, OnceLock, TryLockError,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::Instant,
};

pub(super) struct Slot {
    state: AtomicU8,
    quarantined: AtomicBool,
    payload: Mutex<Option<Job>>,
    emergency: OnceLock<Mutex<Option<Job>>>,
}

pub(in crate::observation_pipeline) struct SlotLease {
    slot: Arc<Slot>,
    receipt: Arc<JoinReceipt>,
    publisher: Option<JoinPublisher>,
    control: JobControl,
    policy: Option<JobPolicy>,
}

impl Slot {
    pub(super) fn new() -> Self {
        let slot = Self {
            state: AtomicU8::new(0),
            quarantined: AtomicBool::new(false),
            payload: Mutex::new(None),
            emergency: OnceLock::new(),
        };
        drop(slot.payload.try_lock().expect("new cleanup slot"));
        slot
    }
    #[cfg(test)]
    pub(super) fn is_free(&self) -> bool {
        self.state.load(Ordering::Acquire) == 0
    }
    pub(super) fn reserve(self: &Arc<Self>) -> Option<SlotLease> {
        self.state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;
        let (receipt, publisher) = JoinReceipt::pair();
        Some(SlotLease {
            slot: self.clone(),
            receipt,
            publisher: Some(publisher),
            control: JobControl {
                running: Arc::new(AtomicBool::new(true)),
                gate: None,
            },
            policy: Some(JobPolicy::Leaf),
        })
    }

    pub(super) fn step(&self, now: Instant, observer: impl FnOnce()) {
        if self.state.load(Ordering::Acquire) < 2 {
            return;
        }
        let empty = self.poll_payload(&self.payload, now, observer);
        let emergency_empty = self
            .emergency
            .get()
            .is_none_or(|payload| self.poll_payload(payload, now, || {}));
        if empty && emergency_empty && !self.quarantined.load(Ordering::Acquire) {
            // poll_payload released both guards before reuse becomes visible.
            self.state.store(0, Ordering::Release);
        }
    }

    fn poll_payload(
        &self,
        payload: &Mutex<Option<Job>>,
        now: Instant,
        observer: impl FnOnce(),
    ) -> bool {
        let mut guard = match payload.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(error)) => {
                self.quarantined.store(true, Ordering::Release);
                let guard = error.into_inner();
                if let Some(job) = guard.as_ref() {
                    job.note_failure(BoundedFailure::new("cleanup slot lock poisoned"));
                }
                guard
            }
            Err(TryLockError::WouldBlock) => return false,
        };
        let Some(job) = guard.as_mut() else {
            return true;
        };
        if job.quarantined() {
            // Retry bounded metadata only, never execution, join or disposal.
            // The first attempt may have found the shared ledger contended.
            job.try_publish_detected();
            return false;
        }
        match catch_unwind(AssertUnwindSafe(|| {
            observer();
            job.poll(now)
        })) {
            Ok(true) => {
                *guard = None;
                true
            }
            Ok(false) => {
                if job.quarantined() {
                    self.quarantined.store(true, Ordering::Release);
                }
                false
            }
            Err(payload) => {
                job.quarantine(payload, "cleanup scanner job panicked");
                self.quarantined.store(true, Ordering::Release);
                false
            }
        }
    }
}

impl SlotLease {
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn adopt_test_handle(
        self,
        handle: thread::JoinHandle<ActorExit>,
    ) -> ManagedActor {
        self.spawn_with_factory(JobPolicy::Leaf, |_| Ok(handle))
            .expect("owned controlled test handle")
    }
    pub(in crate::observation_pipeline) fn monitor(&self) -> ActorMonitor {
        ActorMonitor {
            receipt: self.receipt.clone(),
            control: self.control.clone(),
        }
    }

    pub(in crate::observation_pipeline) fn bind_gate(
        &mut self,
        gate: crate::observation_pipeline::ingress::gate::PublicationGate,
    ) {
        self.control.gate = Some(gate);
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn receipt(&self) -> Arc<JoinReceipt> {
        self.receipt.clone()
    }

    #[allow(
        clippy::result_large_err,
        reason = "A bounded inline failure keeps lifecycle handoff allocation-free."
    )]
    pub(in crate::observation_pipeline) fn spawn(
        self,
        policy: JobPolicy,
        actor: impl FnOnce(Arc<AtomicBool>) -> ActorExit + Send + 'static,
    ) -> Result<ManagedActor, BoundedFailure> {
        self.spawn_with_factory(policy, |running| {
            thread::Builder::new()
                .name("v2-managed-observation".to_owned())
                .stack_size(super::ACTOR_STACK_BYTES)
                .spawn(move || actor(running))
        })
    }

    #[allow(
        clippy::result_large_err,
        reason = "A bounded inline failure keeps lifecycle handoff allocation-free."
    )]
    pub(super) fn spawn_with_factory(
        mut self,
        policy: JobPolicy,
        factory: impl FnOnce(Arc<AtomicBool>) -> io::Result<thread::JoinHandle<ActorExit>>,
    ) -> Result<ManagedActor, BoundedFailure> {
        self.policy = Some(policy);
        let actor = ManagedActor {
            receipt: self.receipt.clone(),
            control: self.control.clone(),
        };
        match factory(self.control.running.clone()) {
            Ok(handle) => {
                self.submit(Some(handle), None);
                Ok(actor)
            }
            Err(error) => {
                let reason = BoundedFailure::new(&error.to_string());
                self.submit(None, Some(Err(reason)));
                Err(reason)
            }
        }
    }

    pub(in crate::observation_pipeline) fn cancel(mut self, result: Result<(), BoundedFailure>) {
        self.submit(None, Some(result));
    }

    fn submit(
        &mut self,
        handle: Option<thread::JoinHandle<ActorExit>>,
        cancelled: Option<Result<(), BoundedFailure>>,
    ) {
        let Some(publisher) = self.publisher.take() else {
            return;
        };
        let job = Job::new(
            handle,
            publisher,
            self.receipt.clone(),
            self.control.clone(),
            self.policy.take().expect("reserved job policy"),
            cancelled,
        );
        match self.slot.payload.try_lock() {
            Ok(mut guard) if guard.is_none() => {
                *guard = Some(job);
            }
            Err(TryLockError::Poisoned(error)) => {
                let mut guard = error.into_inner();
                if guard.is_none() {
                    job.note_failure(BoundedFailure::new("cleanup handoff lock poisoned"));
                    self.slot.quarantined.store(true, Ordering::Release);
                    *guard = Some(job);
                } else {
                    self.emergency(job);
                }
            }
            _ => {
                self.emergency(job);
            }
        }
        self.slot.state.store(2, Ordering::Release);
    }

    fn emergency(&self, job: Job) {
        job.note_failure(BoundedFailure::new("cleanup handoff ownership contended"));
        self.slot.quarantined.store(true, Ordering::Release);
        // The reservation is non-cloneable; only this token can fill this cell.
        if let Err(unexpected) = self.slot.emergency.set(Mutex::new(Some(job))) {
            // Fail closed without dropping a protected live handle. This branch
            // is structurally unreachable for the sole publisher capability.
            std::mem::forget(unexpected);
        }
    }
}

impl Drop for SlotLease {
    fn drop(&mut self) {
        if self.publisher.is_some() {
            self.control.request_stop();
            self.submit(
                None,
                Some(Err(BoundedFailure::new(
                    "cleanup reservation abandoned before spawn",
                ))),
            );
        }
    }
}

#[cfg(test)]
#[path = "slots_spec.rs"]
mod spec;
