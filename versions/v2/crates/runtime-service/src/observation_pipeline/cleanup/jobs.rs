#[cfg(test)]
use super::ManagedActor;
use super::{ActorMonitor, JobControl, PayloadPermit};
use crate::observation_pipeline::completion::{
    ActorExit, BoundedFailure, FailureRead, JoinDisposition, JoinPublisher, JoinReceipt,
    OwnerPublisher, ReleaseProbe,
};
use std::{
    any::Any,
    mem::ManuallyDrop,
    sync::{Arc, atomic::Ordering},
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub(in crate::observation_pipeline) enum JobPolicy {
    Leaf,
    Owner {
        publisher: OwnerPublisher,
        child: Arc<JoinReceipt>,
        child_control: JobControl,
        permit: Option<PayloadPermit>,
        probes: [ReleaseProbe; 2],
    },
}

impl JobPolicy {
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn owner(
        publisher: OwnerPublisher,
        child: &ManagedActor,
        permit: PayloadPermit,
        probes: [ReleaseProbe; 2],
    ) -> Self {
        Self::from_reserved_child(publisher, &child.monitor(), permit, probes)
    }

    pub(in crate::observation_pipeline) fn from_reserved_child(
        publisher: OwnerPublisher,
        child: &ActorMonitor,
        permit: PayloadPermit,
        probes: [ReleaseProbe; 2],
    ) -> Self {
        Self::Owner {
            publisher,
            child: child.receipt.clone(),
            child_control: child.control.clone(),
            permit: Some(permit),
            probes,
        }
    }
}

/// No strong recorder, ingress, epoch, reducer or arbitrary destructor here.
pub(super) struct Job {
    handle: Option<ManuallyDrop<JoinHandle<ActorExit>>>,
    publisher: Option<JoinPublisher>,
    pub(super) receipt: Arc<JoinReceipt>,
    control: JobControl,
    policy: JobPolicy,
    joined: Option<JoinDisposition>,
    panic: Option<ManuallyDrop<Box<dyn Any + Send>>>,
    stopping_since: Option<Instant>,
    quarantined: bool,
}

impl Job {
    pub(super) fn new(
        handle: Option<JoinHandle<ActorExit>>,
        publisher: JoinPublisher,
        receipt: Arc<JoinReceipt>,
        control: JobControl,
        policy: JobPolicy,
        cancelled: Option<Result<(), BoundedFailure>>,
    ) -> Self {
        let job = Self {
            handle: handle.map(ManuallyDrop::new),
            publisher: Some(publisher),
            receipt,
            control,
            policy,
            joined: cancelled.map(JoinDisposition::NotSpawned),
            panic: None,
            stopping_since: None,
            quarantined: false,
        };
        if let Some(Err(reason)) = cancelled {
            job.note_failure(reason);
            job.request_stop();
        }
        job
    }

    pub(super) fn note_failure(&self, reason: BoundedFailure) {
        self.receipt.failure().record(reason);
        if let JobPolicy::Owner { publisher, .. } = &self.policy {
            publisher.record_failure(reason);
        }
    }

    pub(super) fn try_publish_detected(&mut self) {
        if let JobPolicy::Owner { publisher, .. } = &mut self.policy {
            publisher.try_publish_detected();
        }
    }

    fn request_stop(&self) {
        self.control.request_stop();
        if let JobPolicy::Owner { child_control, .. } = &self.policy {
            child_control.request_stop();
        }
    }

    pub(super) fn quarantine(&mut self, payload: Box<dyn Any + Send>, reason: &'static str) {
        self.panic = Some(ManuallyDrop::new(payload));
        self.quarantined = true;
        self.note_failure(BoundedFailure::new(reason));
        self.request_stop();
    }

    pub(super) fn quarantined(&self) -> bool {
        self.quarantined
    }

    pub(super) fn poll(&mut self, now: Instant) -> bool {
        if self.quarantined {
            return false;
        }
        if let JobPolicy::Owner {
            child, publisher, ..
        } = &self.policy
        {
            match child.failure().read() {
                FailureRead::Ready(reason) => {
                    publisher.record_failure(reason);
                    self.request_stop();
                }
                FailureRead::Delayed => self.request_stop(),
                FailureRead::Empty => {}
            }
        }
        if !self.control.running.load(Ordering::Acquire) {
            let stopped = *self.stopping_since.get_or_insert(now);
            if now.saturating_duration_since(stopped) >= Duration::from_secs(5) {
                self.note_failure(BoundedFailure::new(
                    "cleanup whole-wait diagnostic deadline exceeded",
                ));
            }
        }
        if let JobPolicy::Owner { publisher, .. } = &self.policy {
            publisher.try_publish_detected();
        }
        if self.joined.is_none() {
            if !self
                .handle
                .as_ref()
                .is_some_and(|handle| handle.is_finished())
            {
                return false;
            }
            let handle =
                ManuallyDrop::into_inner(self.handle.take().expect("owned finished handle"));
            self.joined = Some(match handle.join() {
                Ok(exit) => JoinDisposition::Joined(exit),
                Err(payload) => {
                    self.quarantine(payload, "cleanup actor panicked");
                    JoinDisposition::Joined(ActorExit::incomplete(BoundedFailure::new(
                        "cleanup actor panicked",
                    )))
                }
            });
        }
        let outcome = self.joined.expect("actual disposition");
        if let Some(publisher) = self.publisher.take() {
            publisher.publish(outcome);
        }
        if self.quarantined {
            return false;
        }
        if matches!(outcome, JoinDisposition::Joined(exit) if !exit.cleanup_complete()) {
            self.quarantined = true;
            self.note_failure(outcome.result().err().unwrap_or_else(|| {
                BoundedFailure::new("actor returned without recovery completion")
            }));
            self.request_stop();
            return false;
        }
        match &mut self.policy {
            JobPolicy::Leaf => true,
            JobPolicy::Owner {
                publisher,
                child,
                permit,
                probes,
                ..
            } => {
                let Some(child_outcome) = child.read() else {
                    return false;
                };
                if let Err(reason) = child_outcome.result() {
                    publisher.record_failure(reason);
                }
                if matches!(child_outcome, JoinDisposition::Joined(exit) if !exit.cleanup_complete())
                {
                    publisher
                        .record_failure(BoundedFailure::new("child recovery remains incomplete"));
                    publisher.try_publish_detected();
                    return false;
                }
                match child.failure().read() {
                    FailureRead::Ready(reason) => publisher.record_failure(reason),
                    FailureRead::Delayed => return false,
                    FailureRead::Empty => {}
                }
                if !probes.iter().all(ReleaseProbe::is_released) {
                    return false;
                }
                if !publisher.try_complete(outcome) {
                    return false;
                }
                if let Some(permit) = permit.take() {
                    permit.release();
                }
                true
            }
        }
    }

    #[cfg(test)]
    pub(super) fn take_panic_for_test(&mut self) -> Option<Box<dyn Any + Send>> {
        self.panic.take().map(ManuallyDrop::into_inner)
    }

    #[cfg(test)]
    pub(super) fn take_handle_for_test(&mut self) -> Option<JoinHandle<ActorExit>> {
        self.handle.take().map(ManuallyDrop::into_inner)
    }
}
