//! Channel visibility and occupancy commit under one existing telemetry lock.
use super::*;
use std::sync::{MutexGuard, TryLockError, mpsc::TrySendError};

pub(super) fn publish<T>(
    sender: &SyncSender<T>,
    output: T,
    status: &Mutex<SampledWorkerStatus>,
    depth: &AtomicUsize,
    refuse: impl FnOnce(&T, SampledOutputRefusal),
) -> bool {
    publish_observed(sender, output, status, depth, refuse, (|| {}, || {}))
}

fn publication_guard(
    status: &Mutex<SampledWorkerStatus>,
    on_contended: impl FnOnce(),
) -> Option<MutexGuard<'_, SampledWorkerStatus>> {
    match status.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::WouldBlock) => {
            on_contended();
            status.lock().ok()
        }
        Err(TryLockError::Poisoned(_)) => None,
    }
}

fn publish_observed<T>(
    sender: &SyncSender<T>,
    output: T,
    status: &Mutex<SampledWorkerStatus>,
    depth: &AtomicUsize,
    refuse: impl FnOnce(&T, SampledOutputRefusal),
    observers: (impl FnOnce(), impl FnOnce()),
) -> bool {
    let Some(mut guard) = publication_guard(status, observers.1) else {
        refuse(&output, SampledOutputRefusal::AccountingUnavailable);
        return false;
    };
    let result = sender.try_send(output);
    match &result {
        Ok(()) => {
            (observers.0)();
            let occupied = depth
                .load(Ordering::Acquire)
                .checked_add(1)
                .expect("sampled queue accounting overflow");
            assert!(
                occupied <= SAMPLE_QUEUE_CAPACITY,
                "sampled queue exceeds capacity"
            );
            depth.store(occupied, Ordering::Release);
            guard.state = SampledWorkerState::Healthy;
            guard.reason = SampledWorkerReason::None;
            guard.queue_depth = occupied;
            guard.queue_high_water = guard.queue_high_water.max(occupied);
            guard.backoff_us = 0;
            guard.unavailable_reason = None;
        }
        Err(TrySendError::Full(_)) => {
            guard.state = SampledWorkerState::Saturated;
            guard.reason = SampledWorkerReason::OutputSaturated;
            guard.dropped_outputs = guard.dropped_outputs.saturating_add(1);
            guard.unavailable_reason = Some("family output queue is full".to_owned());
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
    drop(guard);
    match result {
        Ok(()) => true,
        Err(TrySendError::Full(output)) => {
            refuse(&output, SampledOutputRefusal::Full);
            true
        }
        Err(TrySendError::Disconnected(output)) => {
            refuse(&output, SampledOutputRefusal::Disconnected);
            false
        }
    }
}

#[cfg(test)]
#[path = "publication_spec.rs"]
mod spec;
