use super::state::{OwnerPoint, OwnerState};
use crate::observation_pipeline::open_interest_audit::CaptureBinding;
use std::{
    any::Any,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::Ordering,
    thread,
    time::Duration,
};
use v2_market_observation::ObservationFamily;

impl OwnerState {
    pub(super) fn drive(&mut self, observe: &mut impl FnMut(OwnerPoint)) {
        if !self.failed && !self.disposal_failed {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| self.run(observe))) {
                self.recover_panic(payload, "observation owner loop panicked");
            }
        }
        loop {
            if !self.disposal_failed {
                match catch_unwind(AssertUnwindSafe(|| self.shutdown_step(observe))) {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(payload) => {
                        self.recover_panic(payload, "observation owner cleanup panicked")
                    }
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    pub(super) fn recover_panic(&mut self, payload: Box<dyn Any + Send>, reason: &str) {
        super::continuation::invalidate(&mut self.processing);
        self.panic = Some(ManuallyDrop::new(payload));
        self.failed = true;
        if let Some(completion) = self.completion.as_ref() {
            completion.record_failure(
                crate::observation_pipeline::completion::BoundedFailure::new(reason),
            );
        }
        self.ingress.close();
        self.running.store(false, Ordering::Release);
        self.supervisor.request_stop();
        self.note_shutdown_wait();
        self.failures.record(Err(reason.to_owned()));
        let mut affected = 0;
        if let Some(item) = self.current.as_ref() {
            affected |= 1 << (item.observation.header.family.code() - 1);
        }
        if self.current_audit.is_some() {
            affected |= 1 << (ObservationFamily::HistoricalOpenInterest.code() - 1);
        }
        if self.timer_active {
            affected |= 1 << (ObservationFamily::ReferencePrice.code() - 1);
            if self
                .settings
                .candidate()
                .observation_policy
                .forced_liquidation_bridge
            {
                affected |= 1 << (ObservationFamily::ForcedLiquidation.code() - 1);
            }
        }
        if self.loss_in_flight
            && let Some(item) = self
                .losses
                .as_ref()
                .and_then(|batch| batch.items.get(self.loss_cursor))
        {
            affected |= 1 << (item.loss.family.code() - 1);
        }
        if affected == 0 {
            affected = crate::observation_pipeline::lifecycle::enabled_mask(&self.settings);
        }
        self.authority.fail_owner(affected);
        self.invalidate_interrupted();
        // Invalidate the failed domain state's current capture without moving
        // old-A counters/rows into it. No normal calculation/publication resumes.
        if let Some(recorder) = self.recorder.recorder.as_ref() {
            for family in ObservationFamily::ALL {
                if affected & (1 << (family.code() - 1)) != 0
                    && crate::observation_pipeline::family_enabled(family, &self.settings)
                {
                    recorder.mark_accounting_failed(family);
                }
            }
        }
        let payload = ManuallyDrop::into_inner(self.panic.take().unwrap());
        if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
            self.panic = Some(ManuallyDrop::new(secondary));
            self.disposal_failed = true;
            self.failures
                .record(Err("observation owner panic disposal failed".to_owned()));
        }
    }

    pub(super) fn invalidate_interrupted(&mut self) {
        if let Some(item) = self.current.as_ref() {
            self.authority
                .fail_owner(1 << (item.observation.header.family.code() - 1));
            invalidate(&item.capture_binding, item.observation.header.family);
        }
        self.current = None;
        if let Some(item) = self.current_audit.as_ref() {
            self.authority
                .fail_owner(1 << (ObservationFamily::HistoricalOpenInterest.code() - 1));
            invalidate(&item.binding, ObservationFamily::HistoricalOpenInterest);
        }
        self.current_audit = None;
        if self.timer_active {
            if let Some(recorder) = self.timer_recorder.as_ref() {
                recorder.mark_accounting_failed(ObservationFamily::ReferencePrice);
                if self
                    .settings
                    .candidate()
                    .observation_policy
                    .forced_liquidation_bridge
                {
                    recorder.mark_accounting_failed(ObservationFamily::ForcedLiquidation);
                }
            }
            self.timer_active = false;
        }
        self.timer_recorder = None;
        if self.loss_in_flight {
            if let Some(item) = self
                .losses
                .as_ref()
                .and_then(|batch| batch.items.get(self.loss_cursor))
            {
                invalidate(&item.binding, item.loss.family);
            }
            // A possibly completed transfer must not run a second time.
            self.loss_cursor += 1;
            self.loss_in_flight = false;
        }
    }

    pub(super) fn discard_failed_work(&mut self) {
        // Popped ownership is retained before failure accounting. If a later
        // recovery operation unwinds, the same binding remains in this context.
        if self.current.is_none() {
            self.current = self.receiver.try_next();
        }
        if let Some(item) = self.current.as_ref() {
            self.authority
                .fail_owner(1 << (item.observation.header.family.code() - 1));
            invalidate(&item.capture_binding, item.observation.header.family);
        }
        self.current = None;
        if self.current_audit.is_none() {
            self.current_audit = self.audit.try_next();
        }
        if let Some(item) = self.current_audit.as_ref() {
            self.authority
                .fail_owner(1 << (ObservationFamily::HistoricalOpenInterest.code() - 1));
            invalidate(&item.binding, ObservationFamily::HistoricalOpenInterest);
        }
        self.current_audit = None;
    }
}

impl super::startup::Startup {
    pub(super) fn invalidate_partial(&mut self) {
        let input = self
            .inputs
            .as_ref()
            .expect("partial recovery retains original inputs");
        if let Some(item) = self.current.as_ref() {
            input
                .context
                .capture_authority
                .fail_owner(1 << (item.observation.header.family.code() - 1));
            invalidate(&item.capture_binding, item.observation.header.family);
        }
        self.current = None;
        if let Some(item) = self.current_audit.as_ref() {
            invalidate(&item.binding, ObservationFamily::HistoricalOpenInterest);
        }
        self.current_audit = None;
        if self.loss_in_flight {
            if let Some(item) = self
                .losses
                .as_ref()
                .and_then(|batch| batch.items.get(self.loss_cursor))
            {
                invalidate(&item.binding, item.loss.family);
            }
            self.loss_cursor += 1;
            self.loss_in_flight = false;
        }
    }

    pub(super) fn recover_partial_step(&mut self) -> bool {
        use crate::observation_pipeline::completion::{BoundedFailure, JoinDisposition};
        let started = *self
            .shutdown_started
            .get_or_insert_with(std::time::Instant::now);
        if !self.deadline_reported && started.elapsed() >= Duration::from_secs(5) {
            self.deadline_reported = true;
            let reason = "owner startup whole-wait diagnostic deadline exceeded";
            self.completion.record_failure(BoundedFailure::new(reason));
            self.failures.record(Err(reason.to_owned()));
        }
        let input = self
            .inputs
            .as_mut()
            .expect("partial startup retains inputs");
        input.ingress.close();
        self.child_monitor.request_stop();
        let publishers_finished = input.ingress.publishers_finished();
        if self.current.is_none() {
            self.current = input.receiver.try_next();
        }
        let ordinary_empty = self.current.is_none();
        if let Some(item) = self.current.as_ref() {
            input
                .context
                .capture_authority
                .fail_owner(1 << (item.observation.header.family.code() - 1));
            invalidate(&item.capture_binding, item.observation.header.family);
        }
        self.current = None;
        if self.current_audit.is_none() {
            self.current_audit = input.context.audit_receiver.try_next();
        }
        if let Some(item) = self.current_audit.as_ref() {
            input
                .context
                .capture_authority
                .fail_owner(1 << (ObservationFamily::HistoricalOpenInterest.code() - 1));
            invalidate(&item.binding, ObservationFamily::HistoricalOpenInterest);
        }
        self.current_audit = None;
        if self.losses.is_none() {
            self.losses = Some(input.ingress.take_bound_losses());
            self.loss_cursor = 0;
        }
        let batch = self.losses.as_ref().unwrap();
        while let Some(item) = batch.items.get(self.loss_cursor) {
            self.loss_in_flight = true;
            item.persist(batch.poisoned_families);
            self.loss_cursor += 1;
            self.loss_in_flight = false;
        }
        let losses_drained = !batch.contended;
        self.losses = None;
        self.loss_cursor = 0;
        if let Some(supervisor) = self.supervisor.as_ref() {
            supervisor.recover_exited(
                &input.settings,
                &input.context.capture_authority,
                &mut self.orphan,
            );
        }
        let child_complete =
            self.child_monitor
                .receipt()
                .read()
                .is_some_and(|outcome| match outcome {
                    JoinDisposition::NotSpawned(_) => true,
                    JoinDisposition::Joined(exit) => exit.cleanup_complete(),
                });
        publishers_finished
            && ordinary_empty
            && losses_drained
            && input.context.audit_receiver.pending() == 0
            && input.context.capture_authority.is_quiescent()
            && child_complete
    }
}

fn invalidate(binding: &CaptureBinding, family: ObservationFamily) {
    binding.note_accounting_failed(family);
    if let Some(recorder) = binding.recorder() {
        recorder.mark_accounting_failed(family);
    }
}
