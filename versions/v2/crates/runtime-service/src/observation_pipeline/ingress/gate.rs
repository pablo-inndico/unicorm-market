use std::sync::{
    Arc, Weak,
    atomic::{AtomicUsize, Ordering},
};

use super::wake::OwnerWake;

const CLOSED: usize = 1 << (usize::BITS - 1);
const PUBLISHERS: usize = CLOSED - 1;

#[cfg(test)]
use std::sync::atomic::AtomicBool;

/// Irreversible external admission boundary shared by all pipeline producers.
#[derive(Clone, Default)]
pub(crate) struct PublicationGate {
    state: Arc<AtomicUsize>,
    wake: Option<Weak<OwnerWake>>,
    #[cfg(test)]
    closed_observed: Arc<AtomicBool>,
}

/// Holds admission through binding, channel send and loss/overflow accounting.
pub(crate) struct PublicationLease<'a> {
    state: &'a AtomicUsize,
    wake: Option<&'a Weak<OwnerWake>>,
}

impl PublicationGate {
    pub(super) fn with_wake(wake: &Arc<OwnerWake>) -> Self {
        Self {
            wake: Some(Arc::downgrade(wake)),
            ..Default::default()
        }
    }

    pub(crate) fn try_enter(&self) -> Option<PublicationLease<'_>> {
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                if state & CLOSED == 0 && state < PUBLISHERS {
                    Some(state + 1)
                } else {
                    None
                }
            })
            .ok()
            .map(|_| PublicationLease {
                state: &self.state,
                wake: self.wake.as_ref(),
            })
    }

    pub(crate) fn close(&self) {
        let previous = self.state.fetch_or(CLOSED, Ordering::AcqRel);
        if previous & CLOSED == 0 {
            notify_owner(self.wake.as_ref());
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state.load(Ordering::Acquire) & CLOSED != 0
    }

    /// Read before observing receiver emptiness, never after that observation.
    pub(crate) fn is_closed_and_idle(&self) -> bool {
        let state = self.state.load(Ordering::Acquire);
        #[cfg(test)]
        if state & CLOSED != 0 {
            self.closed_observed.store(true, Ordering::Release);
        }
        state == CLOSED
    }

    #[cfg(test)]
    pub(crate) fn closed_was_observed(&self) -> bool {
        self.closed_observed.load(Ordering::Acquire)
    }
}

impl Drop for PublicationLease<'_> {
    fn drop(&mut self) {
        let previous = self.state.fetch_sub(1, Ordering::Release);
        if previous == (CLOSED | 1) {
            notify_owner(self.wake);
        }
    }
}

fn notify_owner(wake: Option<&Weak<OwnerWake>>) {
    if let Some(wake) = wake.and_then(Weak::upgrade) {
        wake.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[test]
    fn close_is_shared_irreversible_and_waits_for_admitted_publishers() {
        let gate = PublicationGate::default();
        let other = gate.clone();
        let lease = gate.try_enter().expect("open admission");
        other.close();
        assert!(gate.is_closed());
        assert!(!gate.is_closed_and_idle());
        assert!(gate.try_enter().is_none());
        drop(lease);
        assert!(other.is_closed_and_idle());
        gate.close();
        assert!(other.try_enter().is_none());
    }

    #[test]
    fn publisher_count_exhaustion_cannot_wrap_or_reopen_the_gate() {
        let gate = PublicationGate {
            state: Arc::new(AtomicUsize::new(PUBLISHERS)),
            ..Default::default()
        };
        assert!(gate.try_enter().is_none());
        assert_eq!(gate.state.load(Ordering::Acquire), PUBLISHERS);
        gate.close();
        assert!(gate.try_enter().is_none());
        assert_eq!(gate.state.load(Ordering::Acquire), usize::MAX);
    }

    #[test]
    fn idle_acquire_observes_writes_before_the_final_publisher_release() {
        let gate = PublicationGate::default();
        let value = AtomicUsize::new(0);
        let (entered_tx, entered_rx) = mpsc::sync_channel(1);
        let (resume_tx, resume_rx) = mpsc::sync_channel(1);
        std::thread::scope(|scope| {
            let publisher_gate = &gate;
            let publisher_value = &value;
            scope.spawn(move || {
                let _lease = publisher_gate.try_enter().expect("publisher lease");
                entered_tx.send(()).unwrap();
                if resume_rx.recv_timeout(Duration::from_secs(2)).is_ok() {
                    publisher_value.store(7, Ordering::Relaxed);
                }
            });
            entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            gate.close();
            assert!(!gate.is_closed_and_idle());
            resume_tx.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !gate.is_closed_and_idle() {
                assert!(
                    Instant::now() < deadline,
                    "publisher did not release its lease"
                );
                std::thread::yield_now();
            }
            assert_eq!(value.load(Ordering::Relaxed), 7);
        });
    }
}
