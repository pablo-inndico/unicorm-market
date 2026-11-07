use std::{sync::atomic::Ordering, thread};

mod binding;
pub(super) mod continuation;
mod liquidation;
mod publish;
mod recovery;
mod run;
mod shutdown;
mod startup;
pub(super) use startup::OwnerInputs;
mod state;
mod timer;

#[cfg(test)]
mod shutdown_spec;

pub(super) struct ObservationOwner;
pub(super) struct CompletedOwner(());

impl ObservationOwner {
    #[allow(
        clippy::result_large_err,
        reason = "Bounded inline lifecycle failures cannot carry foreign destructors."
    )]
    pub(super) fn start_reserved(
        inputs: OwnerInputs,
        parent: super::cleanup::SlotLease,
        child: super::cleanup::SlotLease,
        permit: super::cleanup::PayloadPermit,
        probes: [super::completion::ReleaseProbe; 2],
        publisher: super::completion::OwnerPublisher,
    ) -> Result<super::cleanup::ManagedActor, super::completion::BoundedFailure> {
        Self::start_observed(inputs, parent, child, permit, probes, publisher, |_| {})
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::result_large_err,
        reason = "Keep fixed lifecycle ownership explicit and bounded; hooks are inlined away in production."
    )]
    fn start_observed(
        inputs: OwnerInputs,
        mut parent: super::cleanup::SlotLease,
        child: super::cleanup::SlotLease,
        permit: super::cleanup::PayloadPermit,
        probes: [super::completion::ReleaseProbe; 2],
        publisher: super::completion::OwnerPublisher,
        mut observe: impl FnMut(startup::StartupPoint) + Send + 'static,
    ) -> Result<super::cleanup::ManagedActor, super::completion::BoundedFailure> {
        use super::{
            cleanup::jobs::JobPolicy,
            completion::{ActorExit, BoundedFailure, RecoveryWitness},
        };
        use std::{
            mem::ManuallyDrop,
            panic::{AssertUnwindSafe, catch_unwind},
        };
        let gate = inputs.ingress.publication_gate();
        parent.bind_gate(gate.clone());
        let child_monitor = child.monitor();
        let policy = JobPolicy::from_reserved_child(publisher, &child_monitor, permit, probes);
        let completion = inputs.completion.clone();
        parent.spawn(policy, move |running| {
            let mut retained = Some(startup::Startup::new(inputs, child, running.clone()));
            loop {
                match catch_unwind(AssertUnwindSafe(|| {
                    let result = retained
                        .as_mut()
                        .unwrap()
                        .execute(&mut observe)
                        .map_err(|reason| BoundedFailure::new(&reason));
                    if let Err(reason) = result {
                        completion.record_failure(reason);
                    }
                    // Explicit heavy teardown must finish BEFORE proof. The
                    // scanner still independently requires actual native join.
                    drop(retained.take().unwrap());
                    ActorExit::after_cleanup(result, RecoveryWitness::owner(CompletedOwner(())))
                })) {
                    Ok(exit) => return exit,
                    Err(payload) => {
                        let reason =
                            BoundedFailure::new("owner startup or final teardown interrupted");
                        completion.record_failure(reason);
                        running.store(false, Ordering::Release);
                        gate.close();
                        child_monitor.request_stop();
                        if let Some(retained) = retained.as_mut() {
                            retained.fail(reason.as_str().to_owned(), Some(payload));
                        } else {
                            if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
                            {
                                let _quarantined = ManuallyDrop::new(secondary);
                                loop {
                                    thread::park();
                                }
                            }
                            return ActorExit::incomplete(reason);
                        }
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod startup_spec;
