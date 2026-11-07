use std::{
    any::Any,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Mutex, atomic::Ordering},
};

use v2_market_observation::ObservationFamily;

use super::super::{family_enabled, incomplete};
use super::ObservationRecorderSet;

const INTERRUPTED: &str = "observation recorder shutdown interrupted";
type RetainedPanic = ManuallyDrop<Mutex<Box<dyn Any + Send>>>;

#[derive(Default, Eq, PartialEq)]
enum WorkerDisposition {
    #[default]
    Unattempted,
    Joining,
    Joined,
    NotSpawned,
}

#[derive(Default)]
struct FamilyShutdown {
    worker: WorkerDisposition,
    finalized: bool,
    // Poison, worker, metadata, marker and panic-disposal: one slot each.
    errors: [Option<String>; 5],
    panic: Option<RetainedPanic>,
    disposal_failed: bool,
}

pub(super) struct ShutdownProgress {
    pub(super) started: bool,
    active: bool,
    senders_closed: bool,
    families: [FamilyShutdown; ObservationFamily::ALL.len()],
    first_failure: Option<String>,
    interrupted: bool,
    terminal_result: Option<Result<(), String>>,
}

impl Default for ShutdownProgress {
    fn default() -> Self {
        Self {
            started: false,
            active: false,
            senders_closed: false,
            families: std::array::from_fn(|_| FamilyShutdown::default()),
            first_failure: None,
            interrupted: false,
            terminal_result: None,
        }
    }
}

impl ShutdownProgress {
    fn record(&mut self, index: usize, kind: usize, reason: String) {
        if self.families[index].errors[kind].is_none() {
            self.first_failure.get_or_insert_with(|| reason.clone());
            self.families[index].errors[kind] = Some(reason);
        }
    }

    fn result(&self) -> Result<(), String> {
        let Some(first) = self.first_failure.as_deref() else {
            return Ok(());
        };
        let mut reasons = vec![first];
        for family in &self.families {
            for reason in family.errors.iter().flatten() {
                if reason != first {
                    reasons.push(reason.as_str());
                }
            }
        }
        if self.interrupted && first != INTERRUPTED {
            reasons.push(INTERRUPTED);
        }
        Err(reasons.join("; "))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ShutdownPoint {
    BeforeJoin(ObservationFamily),
    AfterJoin(ObservationFamily),
    AfterFinalization(ObservationFamily),
}

impl ObservationRecorderSet {
    /// Background-only, exclusive, non-consuming shutdown. Retire every
    /// admission/accounting producer before calling; never resume admission.
    /// May block on worker joins/I/O. Retains progress and the first error across
    /// retry/unwind, and permanently refuses further family-start retries.
    /// Recording failure is NOT proof of incomplete resource cleanup: inspect
    /// shutdown_complete before issuing a recovery-completion witness.
    pub fn close_in_place(&mut self) -> Result<(), String> {
        self.shutdown_observed(|_| {})
    }

    /// True only after resolved native dispositions, terminal marker attempts
    /// and proven panic disposal. Recording may still have failed. False after
    /// interrupted/unproven cleanup; no actor may infer completion from Err.
    #[must_use]
    pub fn shutdown_complete(&self) -> bool {
        self.shutdown_progress.terminal_result.is_some()
    }

    pub(super) fn shutdown(&mut self) -> Result<(), String> {
        self.close_in_place()
    }

    fn shutdown_observed(&mut self, mut observe: impl FnMut(ShutdownPoint)) -> Result<(), String> {
        if let Some(result) = &self.shutdown_progress.terminal_result {
            return result.clone();
        }
        let progress = &mut self.shutdown_progress;
        progress.started = true;
        if progress.active {
            progress.interrupted = true;
            progress
                .first_failure
                .get_or_insert_with(|| INTERRUPTED.to_owned());
        }
        progress.active = true;
        if !progress.senders_closed {
            for (index, family) in self.families.iter_mut().enumerate() {
                let lifecycle = match family.lifecycle.get_mut() {
                    Ok(lifecycle) => lifecycle,
                    Err(error) => {
                        family.status.metadata_state.fetch_max(2, Ordering::AcqRel);
                        progress.record(
                            index,
                            0,
                            format!("{:?}: recorder lifecycle poisoned", family.family),
                        );
                        error.into_inner()
                    }
                };
                lifecycle.sender.take();
            }
            progress.senders_closed = true;
        }
        // Every sender is closed before any native join. Nothing in this
        // function runs on the process scanner or canonical processing path.
        for (index, family) in self.families.iter_mut().enumerate() {
            let lifecycle = family
                .lifecycle
                .get_mut()
                .unwrap_or_else(|error| error.into_inner());
            if progress.families[index].worker == WorkerDisposition::Unattempted {
                observe(ShutdownPoint::BeforeJoin(family.family));
                if let Some(handle) = lifecycle.handle.take() {
                    progress.families[index].worker = WorkerDisposition::Joining;
                    match handle.join() {
                        Ok(Ok(())) => {}
                        Ok(Err(reason)) => {
                            progress.record(index, 1, format!("{:?}: {reason}", family.family))
                        }
                        Err(payload) => {
                            progress.families[index].panic =
                                Some(ManuallyDrop::new(Mutex::new(payload)));
                            progress.record(
                                index,
                                1,
                                format!("{:?}: worker panicked", family.family),
                            );
                        }
                    }
                    progress.families[index].worker = WorkerDisposition::Joined;
                } else {
                    progress.families[index].worker = WorkerDisposition::NotSpawned;
                }
                observe(ShutdownPoint::AfterJoin(family.family));
            }
            if progress.families[index].worker == WorkerDisposition::Joining {
                progress.record(
                    index,
                    1,
                    format!("{:?}: native join outcome unproven", family.family),
                );
                continue;
            }
            if !progress.families[index].disposal_failed
                && let Some(payload) = progress.families[index].panic.take()
            {
                let payload = ManuallyDrop::into_inner(payload)
                    .into_inner()
                    .unwrap_or_else(|error| error.into_inner());
                if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                    progress.families[index].panic = Some(ManuallyDrop::new(Mutex::new(secondary)));
                    progress.families[index].disposal_failed = true;
                    family.status.metadata_state.fetch_max(2, Ordering::AcqRel);
                    progress.record(
                        index,
                        4,
                        format!("{:?}: worker panic disposal failed", family.family),
                    );
                }
            }
            if progress.families[index].finalized {
                continue;
            }
            let metadata_state = family.status.metadata_state.load(Ordering::Acquire);
            if metadata_state == 2 {
                progress.record(
                    index,
                    2,
                    format!("{:?}: unaccounted observation metadata", family.family),
                );
            }
            if (family_enabled(family.family, &self.settings) || metadata_state != 0)
                && family.status.complete.load(Ordering::Acquire) != 1
            {
                let family_root = Self::family_root(
                    &self.root,
                    self.settings.revision(),
                    self.settings.fingerprint(),
                    &self.base_capture_run_id,
                    family.family,
                );
                if let Err(reason) = incomplete::write_terminal_failed(
                    &family_root,
                    &self.settings,
                    &self.base_capture_run_id,
                    family.family,
                    &family.status,
                ) {
                    progress.record(index, 3, format!("{:?}: {reason}", family.family));
                }
            }
            progress.families[index].finalized = true;
            observe(ShutdownPoint::AfterFinalization(family.family));
        }
        progress.active = false;
        let result = progress.result();
        if progress.families.iter().all(|family| {
            family.finalized
                && !family.disposal_failed
                && matches!(
                    family.worker,
                    WorkerDisposition::Joined | WorkerDisposition::NotSpawned
                )
        }) {
            progress.terminal_result = Some(result.clone());
        }
        result
    }
}

#[cfg(test)]
#[path = "shutdown_spec.rs"]
mod spec;
