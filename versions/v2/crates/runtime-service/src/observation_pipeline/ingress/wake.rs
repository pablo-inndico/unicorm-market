//! One advisory hint per existing ingress; it never grants queue or close authority.
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, TrySendError},
    },
    thread::{self, Thread},
};

pub(crate) const MAINTENANCE_WAIT_US: u64 = 1_000;

/// Advisory hint shared by one activation's senders and sole receiver.
/// Payload fences, gate counters and native joins retain lifecycle authority.
#[derive(Default)]
pub(crate) struct OwnerWake {
    pending: AtomicBool,
    owner: OnceLock<Thread>,
}

impl OwnerWake {
    /// Cold binding by the actual receiver thread; producers never initialize it.
    pub(crate) fn bind_current(&self) -> Result<(), &'static str> {
        let current = thread::current();
        let owner = self.owner.get_or_init(|| current.clone());
        if owner.id() == current.id() {
            Ok(())
        } else {
            Err("observation owner already bound to another thread")
        }
    }

    /// Coalesces hints without application waits, allocation or target creation.
    /// Native scheduling and progress of the first notifier are not time-bounded.
    pub(crate) fn notify(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            if let Some(owner) = self.owner.get() {
                owner.unpark();
            }
        }
    }

    /// Final owner predicate check; a hint is never queue or closure authority.
    pub(crate) fn take_pending(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }
}

/// Preserves the original bounded admission result; only accepted work signals.
pub(crate) struct WakeSender<T> {
    sender: SyncSender<T>,
    wake: Arc<OwnerWake>,
}

impl<T> WakeSender<T> {
    /// Cold construction over the already allocated family channel.
    pub(crate) fn new(sender: SyncSender<T>, wake: Arc<OwnerWake>) -> Self {
        Self { sender, wake }
    }

    /// Returns the identical item on Full/Disconnected; never waits for capacity.
    pub(crate) fn try_send(&self, item: T) -> Result<(), TrySendError<T>> {
        self.sender.try_send(item)?;
        self.wake.notify();
        Ok(())
    }
}

impl OwnerWake {
    /// A foreign caller cannot consume the actual owner's pending predicate.
    pub(crate) fn wait_for(&self, timeout: std::time::Duration) -> Result<(), &'static str> {
        if self
            .owner
            .get()
            .is_none_or(|owner| owner.id() != thread::current().id())
        {
            return Err("observation wait requires its bound owner thread");
        }
        // No callback or unknown operation may separate this check from parking.
        if !self.take_pending() {
            thread::park_timeout(timeout);
        }
        Ok(())
    }
}

impl super::ObservationReceiver {
    /// Binds only on the native observation owner before initial publication.
    pub(crate) fn bind_owner(&self) -> Result<(), &'static str> {
        self.wake.bind_current()
    }

    /// Idle-only advisory park with the existing1000us maintenance fallback.
    pub(crate) fn wait_idle(&self) -> Result<(), &'static str> {
        self.wake
            .wait_for(std::time::Duration::from_micros(MAINTENANCE_WAIT_US))
    }
}

/// Conservative requested Arc backing, including header and possible padding.
#[cfg(test)]
pub(crate) const RETAINED_BACKING_CHARGE: usize = std::mem::size_of::<OwnerWake>()
    + 2 * std::mem::size_of::<usize>()
    + std::mem::align_of::<OwnerWake>();

#[cfg(test)]
#[path = "wake_spec.rs"]
mod spec;
