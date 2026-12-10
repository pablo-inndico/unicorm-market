use super::completion::{ActorExit, BoundedFailure, JoinReceipt};
use std::{
    mem::ManuallyDrop,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) mod jobs;
mod slots;
pub(super) use slots::SlotLease;

const PROCESS_SLOTS: usize = 128;
pub(super) const ACTOR_STACK_BYTES: usize = 2 * 1024 * 1024;
static ROOT: OnceLock<&'static CleanupRoot> = OnceLock::new();
static INITIALIZATION: AtomicU8 = AtomicU8::new(0);
static WORKERS_STARTED: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
pub(super) struct PayloadGate(Arc<AtomicBool>);
pub(super) struct PayloadPermit(Arc<AtomicBool>);

impl PayloadGate {
    pub(super) fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub(super) fn try_acquire(&self) -> Option<PayloadPermit> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| PayloadPermit(self.0.clone()))
    }
}

impl PayloadPermit {
    /// Only verified cleanup or known pre-payload cancellation may call this.
    /// Default Drop is fail-closed and deliberately does not release permission.
    pub(super) fn release(self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone)]
pub(super) struct JobControl {
    running: Arc<AtomicBool>,
    gate: Option<super::ingress::gate::PublicationGate>,
}

impl JobControl {
    fn request_stop(&self) {
        if let Some(gate) = &self.gate {
            gate.close();
        }
        self.running.store(false, Ordering::Release);
    }
}

pub(super) struct ManagedActor {
    receipt: Arc<JoinReceipt>,
    control: JobControl,
}

/// Read/stop capability shared by a reserved and eventually spawned role.
/// It cannot publish terminal state, own a handle, or stop on ordinary Drop.
#[derive(Clone)]
pub(super) struct ActorMonitor {
    receipt: Arc<JoinReceipt>,
    control: JobControl,
}

impl ActorMonitor {
    pub(super) fn receipt(&self) -> &Arc<JoinReceipt> {
        &self.receipt
    }
    pub(super) fn request_stop(&self) {
        self.control.request_stop();
    }
    #[cfg(test)]
    pub(super) fn is_running(&self) -> bool {
        self.control.running.load(Ordering::Acquire)
    }
    pub(super) fn has_failure(&self) -> bool {
        self.receipt.failure().has_failure()
    }
}

impl ManagedActor {
    #[cfg(test)]
    pub(super) fn monitor(&self) -> ActorMonitor {
        ActorMonitor {
            receipt: self.receipt.clone(),
            control: self.control.clone(),
        }
    }
    pub(super) fn receipt(&self) -> &Arc<JoinReceipt> {
        &self.receipt
    }
    pub(super) fn request_stop(&self) {
        self.control.request_stop();
    }
}

impl Drop for ManagedActor {
    fn drop(&mut self) {
        self.request_stop();
    }
}

/// Process root owns only leaf cleanup metadata, never actor recovery objects.
pub(super) struct CleanupRoot {
    slots: Box<[Arc<slots::Slot>]>,
    worker: OnceLock<ManuallyDrop<thread::JoinHandle<()>>>,
}

impl CleanupRoot {
    /// Conservative root metadata plus its requested scanner stack. Test/load
    /// accounting adds both explicitly requested actor stacks separately.
    #[cfg(test)]
    pub(super) fn fixed_metadata_and_stack_charge() -> usize {
        use super::completion::{OwnerCompletion, ledger::CompletionLedger};
        use super::ingress::wake::{OwnerWake, RETAINED_BACKING_CHARGE};
        // One production pipeline: occupied root jobs plus serialized overlaps.
        // This is a conservative reserve, not measured per-owner overhead.
        let wake_reserve = (PROCESS_SLOTS + 2)
            * (RETAINED_BACKING_CHARGE + 4 * std::mem::size_of::<std::sync::Weak<OwnerWake>>());
        let per_job = std::mem::size_of::<JoinReceipt>()
            + std::mem::size_of::<OwnerCompletion>()
            + std::mem::size_of::<CompletionLedger>()
            + 6 * std::mem::size_of::<usize>();
        std::mem::size_of::<Self>()
            + PROCESS_SLOTS
                * (std::mem::size_of::<slots::Slot>()
                    + 2 * per_job
                    + 2 * std::mem::size_of::<usize>())
            + 128 * 1024
            + wake_reserve
    }

    fn isolated(capacity: usize) -> Self {
        Self {
            slots: (0..capacity)
                .map(|_| Arc::new(slots::Slot::new()))
                .collect(),
            worker: OnceLock::new(),
        }
    }

    /// Only the first activation initializes; concurrent callers never wait.
    #[allow(
        clippy::result_large_err,
        reason = "A bounded inline failure keeps lifecycle handoff allocation-free."
    )]
    pub(super) fn global() -> Result<&'static Self, BoundedFailure> {
        match INITIALIZATION.load(Ordering::Acquire) {
            2 => return Ok(*ROOT.get().expect("ready process cleanup root")),
            1 => return Err(BoundedFailure::new("cleanup root initialization pending")),
            3 => return Err(BoundedFailure::new("cleanup root initialization failed")),
            _ => {}
        }
        if INITIALIZATION
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(BoundedFailure::new("cleanup root initialization pending"));
        }
        let root: &'static Self = Box::leak(Box::new(Self::isolated(PROCESS_SLOTS)));
        if ROOT.set(root).is_err() {
            INITIALIZATION.store(3, Ordering::Release);
            return Err(BoundedFailure::new(
                "cleanup root ownership invariant failed",
            ));
        }
        let started = thread::Builder::new()
            .name("v2-observation-cleanup".to_owned())
            .stack_size(128 * 1024)
            .spawn(move || {
                loop {
                    root.step();
                    thread::sleep(Duration::from_millis(1));
                }
            });
        match started {
            Ok(handle) => {
                let _ = root.worker.set(ManuallyDrop::new(handle));
                WORKERS_STARTED.fetch_add(1, Ordering::Relaxed);
                INITIALIZATION.store(2, Ordering::Release);
                Ok(root)
            }
            Err(_) => {
                INITIALIZATION.store(3, Ordering::Release);
                Err(BoundedFailure::new("cleanup service spawn failed"))
            }
        }
    }

    pub(super) fn reserve_pair(&self) -> Option<(SlotLease, SlotLease)> {
        let mut available = self.slots.iter().filter_map(slots::Slot::reserve);
        let first = available.next()?;
        let second = available.next()?;
        Some((first, second))
    }

    #[cfg(test)]
    pub(super) fn reserve_leaf_for_test(&self) -> Option<SlotLease> {
        self.slots.iter().find_map(slots::Slot::reserve)
    }

    pub(super) fn step(&self) {
        self.step_at(Instant::now());
    }
    fn step_at(&self, now: Instant) {
        for slot in &self.slots {
            slot.step(now, || {});
        }
    }
    #[cfg(test)]
    fn free_slots(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_free()).count()
    }
}

#[cfg(test)]
mod spec;
