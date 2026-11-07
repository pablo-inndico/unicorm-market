//! Actual existing-actor candidate export; no durable/full-history authority.
use crate::observation_pipeline::{
    completion::{BoundedFailure, JoinReceipt},
    owner::continuation::ParentCapture,
};
use std::{
    any::Any,
    mem::ManuallyDrop,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
use v2_market_dataset::{BaseCaptureRunId, DatasetRecorderStatus};
use v2_runtime_core::SharedSettingsSnapshot;
#[cfg(all(test, unix))]
mod after_write_spec;
mod budget;
mod control;
#[cfg(test)]
mod custody_spec;
mod intent;
#[cfg(test)]
mod native_fixture;
#[cfg(test)]
pub(in crate::observation_pipeline) mod native_support;
#[cfg(all(test, unix))]
mod queued_native_spec;
#[cfg(all(test, unix))]
mod queued_snapshot;
#[cfg(test)]
mod queued_support;
mod session;
#[cfg(test)]
mod spec;
mod status;
mod step;
#[cfg(all(test, unix))]
mod unwind_support;
pub(super) use control::Control;
pub(super) use intent::Intent;
pub(super) use session::Worker;
pub(super) use status::{Phase, Status, TerminalOutcome};
pub(super) fn check_budget(
    settings: &SharedSettingsSnapshot,
    route: &Control,
) -> Result<(), &'static str> {
    budget::check(settings, route.anchor_len).map(|_| ())
}

type Panic = Box<dyn Any + Send>;
struct Epoch {
    generation: AtomicU64,
    alive: AtomicBool,
}
/// Lightweight cancellation has no capture, cursor or directory ownership.
#[derive(Clone)]
pub(super) struct Cancel {
    epoch: Arc<Epoch>,
}
impl Cancel {
    fn invalidate(&self) {
        if self
            .epoch
            .generation
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_add(1))
            .is_err()
        {
            self.epoch.alive.store(false, Ordering::SeqCst);
        }
    }
    fn stop(&self) {
        self.epoch.alive.store(false, Ordering::SeqCst);
        self.invalidate();
    }
    fn generation(&self) -> u64 {
        self.epoch.generation.load(Ordering::SeqCst)
    }
    fn valid(&self, serial: u64) -> bool {
        self.epoch.alive.load(Ordering::SeqCst) && self.generation() == serial
    }
}
struct Light {
    serial: u64,
    parent: Arc<AtomicBool>,
}
struct Queued {
    intent: Arc<Intent>,
    capture: Option<Box<ParentCapture>>,
    panic: Option<ManuallyDrop<Panic>>,
    parent: Arc<AtomicBool>,
    deadline: Instant,
}
struct Meta {
    desired: Option<Arc<Intent>>,
    ready: Option<Arc<BaseCaptureRunId>>,
    queued: Option<Queued>,
    active: Option<Light>,
    status: Status,
    parent_probe: Instant,
    quarantined: bool,
    completed_parent: Option<Arc<AtomicBool>>,
    terminal: Option<Arc<TerminalOutcome>>,
}
#[cfg(all(test, unix))]
mod backpressure_spec;
#[cfg(all(test, unix))]
mod failure_spec;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod native_spec;
#[cfg(all(test, unix))]
mod native_stop_reset_spec;
#[cfg(all(test, unix))]
mod pipe_fixture;
