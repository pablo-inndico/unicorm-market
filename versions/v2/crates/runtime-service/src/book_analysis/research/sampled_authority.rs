//! Nonwaiting current-authority reads keep contention distinct from retired state.
use std::sync::{Mutex, TryLockError};
pub(super) fn read<T, U>(
    state: &Mutex<T>,
    select: impl FnOnce(&T) -> Option<U>,
) -> Result<Option<U>, &'static str> {
    match state.try_lock() {
        Ok(s) => select(&s).map(Some).ok_or("APPLIED_SETTINGS_UNAVAILABLE"),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Poisoned(_)) => Err("RUNTIME_AUTHORITY_POISONED"),
    }
}
