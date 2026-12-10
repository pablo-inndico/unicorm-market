use std::{
    any::Any,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, TryLockError, atomic::Ordering},
};

use v2_market_observation::ObservationFamily;

use super::{
    LinkedRecorderState,
    finalization::capture_health,
    worker::{RecoveryPoint, SupervisorState},
};

impl SupervisorState {
    pub(super) fn fail(&mut self, reason: &str) {
        self.faulted.store(true, Ordering::Release);
        self.running.store(false, Ordering::Release);
        if let Some(receipt) = self.failure_receipt.as_ref() {
            receipt
                .failure()
                .record(crate::observation_pipeline::completion::BoundedFailure::new(reason));
        }
        self.failures.record(Err(reason.to_owned()));
        for family in ObservationFamily::ALL {
            for recorder in [&self.recorder, &self.epoch_handoff].into_iter().flatten() {
                recorder.mark_accounting_failed(family);
            }
            if let Some(recorder) = self.exclusive.as_ref() {
                recorder.mark_accounting_failed(family);
            }
        }
    }

    pub(super) fn recover_panic(&mut self, payload: Box<dyn Any + Send>, reason: &str) {
        self.panic = Some(ManuallyDrop::new(payload));
        // Revocation and original-capture invalidation precede opaque Drop.
        self.fail(reason);
        let payload = ManuallyDrop::into_inner(self.panic.take().unwrap());
        if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
            self.panic = Some(ManuallyDrop::new(secondary));
            self.disposal_failed = true;
            self.fail("linked recorder panic disposal failed");
        }
    }

    /// Clear aliases only while retaining the exact original owner. Unexpected
    /// distinct published ownership is quarantine, never replace-and-drop.
    pub(super) fn publish(&mut self, next: LinkedRecorderState, clear: bool) -> bool {
        let target = self.published.clone();
        let (mut published, poisoned) = match target.try_write() {
            Ok(guard) => (guard, false),
            Err(TryLockError::Poisoned(error)) => (error.into_inner(), true),
            Err(TryLockError::WouldBlock) => return false,
        };
        if self.recorder.is_none() && self.exclusive.is_none() {
            self.recorder = published.recorder.clone();
            if let Some(recorder) = self.recorder.as_ref() {
                self.active_capture = Some(recorder.base_capture_run_id().clone());
            }
        }
        if poisoned && !self.publication_failure_reported {
            self.publication_failure_reported = true;
            self.fail("linked recorder published state poisoned");
            if let Some(recorder) = published.recorder.as_ref() {
                for family in ObservationFamily::ALL {
                    recorder.mark_accounting_failed(family);
                }
            }
        }
        if published.recorder.as_ref().is_some_and(|value| {
            !self
                .recorder
                .as_ref()
                .is_some_and(|owned| Arc::ptr_eq(value, owned))
        }) {
            // Do not clear poison or destroy a recorder whose ownership cannot
            // be reconciled with this actor's single bounded retirement slot.
            if !self.faulted.load(Ordering::Acquire) {
                self.fail("linked recorder published ownership mismatch");
            }
            published.state = LinkedRecorderState::RecorderUnavailable;
            return false;
        }
        published.state = if self.faulted.load(Ordering::Acquire) {
            LinkedRecorderState::RecorderUnavailable
        } else {
            next
        };
        published.recorder = if clear { None } else { self.recorder.clone() };
        if poisoned {
            target.clear_poison();
        }
        true
    }

    /// Actor-only step: bounded epoch polling and alias tests; exclusive close
    /// may wait on I/O. No recorder cleanup executes under publication guards.
    pub(super) fn retire_step(&mut self, observe: &mut impl FnMut(RecoveryPoint)) -> bool {
        if !self.export_retire() {
            return false;
        }
        if !self.publish(
            self.retiring
                .unwrap_or(LinkedRecorderState::RecorderUnavailable),
            true,
        ) {
            return false;
        }
        if !self.epoch_retired {
            let Some(mut control) = self.authority.try_retirement_control() else {
                return false;
            };
            let ready = match control.poll() {
                Ok(ready) => ready,
                Err(failure) => {
                    if !self.epoch_failure_reported {
                        self.epoch_failure_reported = true;
                        self.failures
                            .record(Err("linked recorder epoch retirement failed".to_owned()));
                    }
                    failure.ready
                }
            };
            if !ready
                || !control.take_completed_with_permit(&mut self.epoch_handoff, &mut self.seal)
            {
                return false;
            }
            self.epoch_retired = true;
            drop(control);
            observe(RecoveryPoint::EpochTransferred);
        }
        if let Some(handoff) = self.epoch_handoff.as_ref() {
            if let Some(original) = self.recorder.as_ref() {
                if !Arc::ptr_eq(original, handoff) {
                    if !self.faulted.load(Ordering::Acquire) {
                        self.fail("linked recorder epoch ownership mismatch");
                    }
                    return false;
                }
                // Duplicate disposal cannot be the final recorder destructor.
                self.epoch_handoff = None;
            } else if self.exclusive.is_none() {
                self.recorder = self.epoch_handoff.take();
                self.active_capture = self
                    .recorder
                    .as_ref()
                    .map(|r| r.base_capture_run_id().clone());
            } else {
                return false;
            }
        }
        if let Some(active) = self.recorder.as_ref() {
            if Arc::strong_count(active) != 1 {
                return false;
            }
            match Arc::try_unwrap(self.recorder.take().unwrap()) {
                Ok(recorder) => self.exclusive = Some(recorder),
                Err(recorder) => {
                    self.recorder = Some(recorder);
                    return false;
                }
            }
            observe(RecoveryPoint::Exclusive);
        }
        if let Some(recorder) = self.exclusive.as_mut() {
            let enabled = super::super::lifecycle::enabled_mask(&self.settings);
            let failed = self
                .seal
                .as_mut()
                .map_or(enabled, |permit| permit.seal(enabled));
            for family in ObservationFamily::ALL {
                if failed & (1 << (family.code() - 1)) != 0 {
                    recorder.mark_accounting_failed(family);
                }
            }
            if !self.health_reported {
                self.health_reported = true;
                self.failures
                    .record(capture_health(recorder, &self.settings));
            }
            let result = recorder.close_in_place();
            #[cfg(all(test, unix))]
            crate::observation_pipeline::linked_recorder::blocked_spec::record_closed(
                recorder,
                result.is_ok(),
            );
            if !self.close_reported {
                self.close_reported = true;
                let capture = recorder.base_capture_run_id();
                self.failures
                    .record(result.map_err(|reason| format!("capture {capture}: {reason}")));
            }
            observe(RecoveryPoint::Closed);
            if !recorder.shutdown_complete() {
                return false;
            }
            // Terminal cached shutdown makes this explicit actor-side Drop
            // independent from consumer aliases and safe across cleanup retry.
            self.exclusive = None;
        }
        self.seal = None;
        self.active_capture = None;
        self.retiring = None;
        self.epoch_retired = false;
        self.epoch_failure_reported = false;
        self.health_reported = false;
        self.close_reported = false;
        true
    }
}
