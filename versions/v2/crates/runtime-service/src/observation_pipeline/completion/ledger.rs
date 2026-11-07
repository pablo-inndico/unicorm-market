use std::sync::{Arc, Mutex, MutexGuard, TryLockError, atomic::Ordering};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{BoundedFailure, FailureRead, JoinDisposition, OwnerCompletion, OwnerPublisher};

#[derive(Clone)]
pub(in crate::observation_pipeline) struct FirstOwnerFailure {
    pub(in crate::observation_pipeline) settings: SharedSettingsSnapshot,
    pub(in crate::observation_pipeline) reason: BoundedFailure,
}

#[derive(Clone, Default)]
pub(in crate::observation_pipeline) struct LedgerSnapshot {
    pub(in crate::observation_pipeline) completed_owners: u64,
    pub(in crate::observation_pipeline) joined_owners: u64,
    pub(in crate::observation_pipeline) not_spawned_owners: u64,
    pub(in crate::observation_pipeline) detected_failed_owners: u64,
    pub(in crate::observation_pipeline) failed_completed_owners: u64,
    pub(in crate::observation_pipeline) first_failure: Option<FirstOwnerFailure>,
    pub(in crate::observation_pipeline) poisoned: bool,
}

impl LedgerSnapshot {
    /// Validate one coherent diagnostic read, not trading/family authority.
    /// A past owner's failure remains retained but never vetoes a newer family.
    pub(in crate::observation_pipeline) fn is_coherent(&self) -> bool {
        !self.poisoned
            && self.completed_owners == self.joined_owners.saturating_add(self.not_spawned_owners)
            && self.failed_completed_owners <= self.completed_owners
            && self.failed_completed_owners <= self.detected_failed_owners
            && (self.detected_failed_owners > 0) == self.first_failure.is_some()
            && self.first_failure.as_ref().is_none_or(|failure| {
                failure.settings.revision() > 0 && !failure.reason.as_str().is_empty()
            })
    }
}

#[allow(
    clippy::large_enum_variant,
    reason = "Fixed inline metadata avoids a heap allocation for each coherent read."
)]
pub(in crate::observation_pipeline) enum LedgerRead {
    Ready(LedgerSnapshot),
    Delayed,
}

/// One first failure plus counters; never a list of retired Settings/owners.
pub(in crate::observation_pipeline) struct CompletionLedger {
    state: Mutex<LedgerSnapshot>,
}

impl CompletionLedger {
    pub(in crate::observation_pipeline) fn new() -> Arc<Self> {
        let ledger = Arc::new(Self {
            state: Mutex::new(LedgerSnapshot::default()),
        });
        drop(ledger.state.try_lock().expect("new completion ledger"));
        ledger
    }

    fn try_guard(&self) -> Option<MutexGuard<'_, LedgerSnapshot>> {
        match self.state.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(error)) => {
                let mut guard = error.into_inner();
                guard.poisoned = true;
                Some(guard)
            }
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub(in crate::observation_pipeline) fn try_snapshot(&self) -> LedgerRead {
        self.try_guard().map_or(LedgerRead::Delayed, |state| {
            LedgerRead::Ready(state.clone())
        })
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_lock_for_test<T>(
        &self,
        operation: impl FnOnce() -> T,
    ) -> T {
        let _guard = self.state.lock().unwrap();
        operation()
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn seed_saturated_for_test(
        &self,
        settings: SharedSettingsSnapshot,
    ) {
        let mut state = self.state.lock().unwrap();
        state.completed_owners = u64::MAX;
        state.joined_owners = u64::MAX;
        state.not_spawned_owners = u64::MAX;
        state.detected_failed_owners = u64::MAX;
        state.failed_completed_owners = u64::MAX;
        state.first_failure = Some(FirstOwnerFailure {
            settings,
            reason: BoundedFailure::new("original"),
        });
    }
}

fn first_cause(owner: &OwnerCompletion) -> Option<Option<BoundedFailure>> {
    match owner.failure.read() {
        FailureRead::Empty => Some(None),
        FailureRead::Ready(reason) => Some(Some(reason)),
        FailureRead::Delayed => None,
    }
}

fn commit_detected(
    owner: &OwnerCompletion,
    state: &mut LedgerSnapshot,
    reason: Option<BoundedFailure>,
) {
    if let Some(reason) = reason
        && !owner.detected_committed.load(Ordering::Acquire)
    {
        state.detected_failed_owners = state.detected_failed_owners.saturating_add(1);
        if state.first_failure.is_none() {
            state.first_failure = Some(FirstOwnerFailure {
                settings: owner.settings.clone(),
                reason,
            });
        }
        owner.detected_committed.store(true, Ordering::Release);
    }
}

impl OwnerPublisher {
    pub(in crate::observation_pipeline) fn try_publish_detected(&self) -> bool {
        let owner = &self.completion;
        let Some(reason) = first_cause(owner) else {
            return false;
        };
        if reason.is_none() {
            return true;
        }
        let Some(mut state) = owner.ledger.try_guard() else {
            return false;
        };
        commit_detected(owner, &mut state, reason);
        true
    }

    /// Caller must already have actual join, child disposition and payload
    /// destruction witnesses. A joined-but-unrecovered actor still cannot finish.
    pub(in crate::observation_pipeline) fn try_complete(
        &mut self,
        disposition: JoinDisposition,
    ) -> bool {
        let owner = &self.completion;
        if owner.outcome.get().is_some() {
            return true;
        }
        if let Err(reason) = disposition.result() {
            owner.record_failure(reason);
        }
        if matches!(disposition, JoinDisposition::Joined(exit) if !exit.cleanup_complete()) {
            self.try_publish_detected();
            return false;
        }
        let Some(mut reason) = first_cause(owner) else {
            return false;
        };
        let Some(mut state) = owner.ledger.try_guard() else {
            return false;
        };
        if state.poisoned && reason.is_none() {
            owner.record_failure(BoundedFailure::new("owner completion ledger poisoned"));
            let Some(observed) = first_cause(owner) else {
                return false;
            };
            reason = observed;
        }
        commit_detected(owner, &mut state, reason);
        state.completed_owners = state.completed_owners.saturating_add(1);
        match disposition {
            JoinDisposition::Joined(_) => {
                state.joined_owners = state.joined_owners.saturating_add(1)
            }
            JoinDisposition::NotSpawned(_) => {
                state.not_spawned_owners = state.not_spawned_owners.saturating_add(1)
            }
        }
        if reason.is_some() {
            state.failed_completed_owners = state.failed_completed_owners.saturating_add(1);
        }
        let result = reason.map_or(Ok(()), Err);
        owner
            .outcome
            .set(disposition.with_result(result))
            .expect("one owner publisher");
        owner.finished.store(true, Ordering::Release);
        true
    }
}
