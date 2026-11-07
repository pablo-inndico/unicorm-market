//! Non-destructive original binding reads and exact acknowledgements.
use super::*;
use std::sync::{MutexGuard, TryLockError};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PendingError {
    Busy,
    Poisoned,
    Identity,
}
impl PositioningCustody {
    fn pending_lock(&self) -> Result<MutexGuard<'_, State>, PendingError> {
        self.state.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => PendingError::Busy,
            TryLockError::Poisoned(_) => PendingError::Poisoned,
        })
    }
    pub(super) fn peek_response(
        &self,
        response: &Response,
    ) -> Result<SharedSettingsSnapshot, PendingError> {
        let request = global_response_request(response);
        let state = self.pending_lock()?;
        state
            .slots
            .iter()
            .flatten()
            .find(|b| b.request == request && b.outcome.is_none())
            .map(|b| b.settings.clone())
            .ok_or(PendingError::Identity)
    }
    pub(super) fn peek_notice(&self) -> Result<Option<CustodiedNotice>, PendingError> {
        let state = self.pending_lock()?;
        Ok(state
            .slots
            .iter()
            .flatten()
            .filter(|b| b.outcome.is_some())
            .min_by_key(|b| b.request.request_sequence)
            .map(|b| CustodiedNotice {
                settings: b.settings.clone(),
                request: b.request,
                outcome: b.outcome.expect("terminal notice"),
            }))
    }
    pub(super) fn acknowledge_response(&self, response: &Response) -> Result<(), PendingError> {
        self.acknowledge(global_response_request(response), None)
    }
    pub(super) fn acknowledge_notice(
        &self,
        request: Request,
        outcome: CustodyOutcome,
    ) -> Result<(), PendingError> {
        self.acknowledge(request, Some(outcome))
    }
    fn acknowledge(
        &self,
        request: Request,
        outcome: Option<CustodyOutcome>,
    ) -> Result<(), PendingError> {
        let mut state = self.pending_lock()?;
        let index = state
            .slots
            .iter()
            .position(|s| {
                s.as_ref()
                    .is_some_and(|b| b.request == request && b.outcome == outcome)
            })
            .ok_or(PendingError::Identity)?;
        state.slots[index] = None;
        Ok(())
    }
}
#[cfg(test)]
#[path = "pending_spec.rs"]
mod spec;

pub(super) struct RetiredBinding {
    pub(super) request: Request,
    pub(super) outcome: Option<CustodyOutcome>,
}
impl PositioningCustody {
    /// The held output is outside the sampler queue; classify before its retire check.
    pub(super) fn mark_response_retired(&self, response: Response) -> Result<(), PendingError> {
        let mut state = self.pending_lock()?;
        let request = global_response_request(&response);
        let binding = state
            .slots
            .iter_mut()
            .flatten()
            .find(|b| b.request == request)
            .ok_or(PendingError::Identity)?;
        let terminal =
            CustodyOutcome::Refused(response, GlobalAccountOutputRefusal::ShutdownRetired);
        if binding.outcome.is_some_and(|old| old != terminal) {
            return Err(PendingError::Identity);
        }
        binding.outcome = Some(terminal);
        Ok(())
    }
    /// Only a joined/retired source may release all remaining original allocations.
    pub(super) fn take_retired_binding(&self) -> Result<Option<RetiredBinding>, PendingError> {
        if !self.retired.load(Ordering::Acquire) {
            return Err(PendingError::Identity);
        }
        let mut state = self.pending_lock()?;
        Ok(state
            .slots
            .iter_mut()
            .find_map(Option::take)
            .map(|b| RetiredBinding {
                request: b.request,
                outcome: b.outcome,
            }))
    }
}
