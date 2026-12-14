use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

pub(super) mod failure;
pub(super) mod ledger;
pub(super) use failure::{BoundedFailure, FailureRead, FailureSlot};
use ledger::CompletionLedger;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) type CompletionResult = Result<(), BoundedFailure>;

/// Sealed role evidence, issued only after retained actor cleanup and teardown.
/// A native join cannot manufacture this witness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RecoveryWitness(());

impl RecoveryWitness {
    pub(super) fn owner(_completed: super::owner::CompletedOwner) -> Self {
        Self(())
    }
    pub(super) fn supervisor(
        _completed: super::linked_recorder_supervisor::CompletedSupervisor,
    ) -> Self {
        Self(())
    }
    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        Self(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ActorExit {
    result: CompletionResult,
    recovery: Option<RecoveryWitness>,
}

impl ActorExit {
    pub(super) fn after_cleanup(result: CompletionResult, witness: RecoveryWitness) -> Self {
        Self {
            result,
            recovery: Some(witness),
        }
    }

    pub(super) fn incomplete(reason: BoundedFailure) -> Self {
        Self {
            result: Err(reason),
            recovery: None,
        }
    }

    pub(super) fn cleanup_complete(&self) -> bool {
        self.recovery.is_some()
    }
    #[allow(
        clippy::result_large_err,
        reason = "Fixed bounded errors avoid foreign destructors and heap allocation on the cleanup scanner."
    )]
    pub(super) fn result(&self) -> CompletionResult {
        self.result
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum JoinDisposition {
    Joined(ActorExit),
    NotSpawned(CompletionResult),
}

impl JoinDisposition {
    #[allow(
        clippy::result_large_err,
        reason = "Fixed bounded errors avoid foreign destructors and heap allocation on the cleanup scanner."
    )]
    pub(super) fn result(&self) -> CompletionResult {
        match self {
            Self::Joined(exit) => exit.result(),
            Self::NotSpawned(result) => *result,
        }
    }

    fn with_result(self, result: CompletionResult) -> Self {
        match self {
            Self::Joined(mut exit) => {
                exit.result = result;
                Self::Joined(exit)
            }
            Self::NotSpawned(_) => Self::NotSpawned(result),
        }
    }
}

/// Actor-visible status has no terminal publisher capability.
pub(crate) struct OwnerCompletion {
    settings: SharedSettingsSnapshot,
    failure: FailureSlot,
    outcome: OnceLock<JoinDisposition>,
    finished: AtomicBool,
    ledger: Arc<CompletionLedger>,
    detected_committed: AtomicBool,
}

pub(super) struct OwnerPublisher {
    completion: Arc<OwnerCompletion>,
}

impl OwnerCompletion {
    pub(super) fn pair(
        settings: SharedSettingsSnapshot,
        ledger: Arc<CompletionLedger>,
    ) -> (Arc<Self>, OwnerPublisher) {
        let completion = Arc::new(Self {
            settings,
            failure: FailureSlot::new(),
            outcome: OnceLock::new(),
            finished: AtomicBool::new(false),
            ledger,
            detected_committed: AtomicBool::new(false),
        });
        (completion.clone(), OwnerPublisher { completion })
    }

    pub(super) fn record_failure(&self, reason: BoundedFailure) {
        // Actual join retires actor writers before terminal publication. Late
        // post-terminal diagnostics cannot rewrite the immutable receipt.
        if self.outcome.get().is_none() {
            self.failure.record(reason);
        }
    }
    pub(super) fn failure(&self) -> &FailureSlot {
        &self.failure
    }
    #[cfg(test)]
    pub(super) fn read(&self) -> Option<&JoinDisposition> {
        self.outcome.get()
    }
    #[cfg(test)]
    pub(crate) fn joined_cleanup_ok_for_test(&self) -> Option<bool> {
        self.outcome.get().map(|outcome| {
            matches!(outcome, JoinDisposition::Joined(exit)
                if exit.cleanup_complete() && exit.result().is_ok())
        })
    }
    /// Read-only terminal notification; only the publisher may set it after
    /// actual disposition, recovery and coherent ledger publication.
    #[cfg(test)]
    pub(crate) fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
}

/// Readers receive no publisher capability. Cancellation is not a fake join.
pub(super) struct JoinReceipt {
    outcome: OnceLock<JoinDisposition>,
    failure: FailureSlot,
}

pub(super) struct JoinPublisher {
    receipt: Arc<JoinReceipt>,
}

impl JoinReceipt {
    pub(super) fn pair() -> (Arc<Self>, JoinPublisher) {
        let receipt = Arc::new(Self {
            outcome: OnceLock::new(),
            failure: FailureSlot::new(),
        });
        (receipt.clone(), JoinPublisher { receipt })
    }

    pub(super) fn read(&self) -> Option<&JoinDisposition> {
        self.outcome.get()
    }

    pub(super) fn failure(&self) -> &FailureSlot {
        &self.failure
    }
}

impl OwnerPublisher {
    pub(super) fn record_failure(&self, reason: BoundedFailure) {
        self.completion.record_failure(reason);
    }
}

impl JoinPublisher {
    /// Unique capability is moved into a reserved cleanup job, never an actor.
    pub(super) fn publish(self, disposition: JoinDisposition) {
        self.receipt
            .outcome
            .set(disposition)
            .expect("one join publisher");
    }
}

#[derive(Clone)]
pub(super) struct ReleaseProbe(Arc<AtomicBool>);
pub(super) struct ReleaseSignal(Arc<AtomicBool>);

impl ReleaseProbe {
    pub(super) fn pair() -> (Self, ReleaseSignal) {
        let released = Arc::new(AtomicBool::new(false));
        (Self(released.clone()), ReleaseSignal(released))
    }

    pub(super) fn is_released(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl ReleaseSignal {
    /// Call only AFTER successful explicit teardown. Default Drop and unwind
    /// deliberately do not publish release; automatic field destruction is later.
    pub(super) fn publish_after_teardown(self) {
        self.0.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod ledger_spec;
#[cfg(test)]
mod spec;
