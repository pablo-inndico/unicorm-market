//! Shared coherence mechanics only; source, loss and recovery policies stay outside.
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Independent writer/revision state. Writers are counted, never serialized here.
#[derive(Default)]
pub(super) struct CurrencyFence {
    pub(super) active: AtomicUsize,
    pub(super) revision: AtomicU64,
    exhausted: AtomicBool,
}

/// Registers a write until Drop publishes its revision and releases its count.
pub(super) struct FenceWrite<'a> {
    fence: &'a CurrencyFence,
    registered: bool,
}

impl CurrencyFence {
    pub(super) fn begin(&self) -> FenceWrite<'_> {
        let registered = self
            .active
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_add(1))
            .is_ok();
        if !registered {
            self.exhausted.store(true, Ordering::SeqCst);
        }
        FenceWrite {
            fence: self,
            registered,
        }
    }

    /// One reader pass; invokes read exactly once even while busy or exhausted.
    /// The callback must copy every row and consumer datum requiring coherence.
    pub(super) fn read_with<T>(&self, read: impl FnOnce() -> T) -> (bool, T) {
        let before = self.revision.load(Ordering::SeqCst);
        let idle_before =
            self.active.load(Ordering::SeqCst) == 0 && !self.exhausted.load(Ordering::SeqCst);
        let value = read();
        let idle_after = self.active.load(Ordering::SeqCst) == 0;
        let after = self.revision.load(Ordering::SeqCst);
        let coherent =
            idle_before && idle_after && before == after && !self.exhausted.load(Ordering::SeqCst);
        (coherent, value)
    }
}

impl Drop for FenceWrite<'_> {
    fn drop(&mut self) {
        if self
            .fence
            .revision
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_add(1))
            .is_err()
        {
            self.fence.exhausted.store(true, Ordering::SeqCst);
        }
        if self.registered {
            self.fence.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
#[path = "currency_fence_spec.rs"]
mod spec;
