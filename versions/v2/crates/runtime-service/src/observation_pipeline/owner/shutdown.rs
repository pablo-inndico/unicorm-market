use super::state::{OwnerPoint, OwnerState};
use std::time::{Duration, Instant};

impl OwnerState {
    pub(super) fn note_shutdown_wait(&mut self) {
        let started = *self.shutdown_started.get_or_insert_with(Instant::now);
        if !self.deadline_reported && started.elapsed() >= Duration::from_secs(5) {
            self.deadline_reported = true;
            self.failures.record(Err(
                "observation owner whole-wait diagnostic deadline exceeded".to_owned(),
            ));
            if let Some(completion) = self.completion.as_ref() {
                completion.record_failure(
                    crate::observation_pipeline::completion::BoundedFailure::new(
                        "observation owner whole-wait diagnostic deadline exceeded",
                    ),
                );
            }
        }
    }

    /// Existing background actor only. A timeout is a diagnostic, not exit,
    /// native join, resource release or a fabricated recovery witness.
    pub(super) fn shutdown_step(&mut self, observe: &mut impl FnMut(OwnerPoint)) -> bool {
        super::continuation::invalidate(&mut self.processing);
        #[cfg(test)]
        super::shutdown_spec::begin_wait_step();
        if self.disposal_failed {
            #[cfg(test)]
            super::shutdown_spec::note_gate(super::shutdown_spec::WaitGate::Disposable, false);
            return false;
        }
        #[cfg(test)]
        super::shutdown_spec::note_gate(super::shutdown_spec::WaitGate::Disposable, true);
        self.note_shutdown_wait();
        self.ingress.close();
        self.supervisor.request_stop();
        if self.failed {
            self.discard_failed_work();
        } else {
            self.apply_audit(observe);
        }
        // A final loss sweep must follow a fresh closed-plus-zero observation.
        let publishers_finished = self.ingress.publishers_finished();
        let ordinary_empty = if self.current.is_none() {
            self.current = self.receiver.try_next();
            self.current.is_none()
        } else {
            false
        };
        if !ordinary_empty {
            // Normal run drained before entering here. Late admitted work may
            // only be a closed-gate lease; retain it for explicit invalidation.
            if !self.failed {
                self.failed = true;
                self.failures.record(Err(
                    "ordinary work survived the final owner drain".to_owned()
                ));
            }
            self.discard_failed_work();
            #[cfg(test)]
            super::shutdown_spec::note_gate(super::shutdown_spec::WaitGate::OrdinaryWork, false);
            return false;
        }
        #[cfg(test)]
        super::shutdown_spec::note_gate(super::shutdown_spec::WaitGate::OrdinaryWork, true);
        let losses_drained = self.drain_losses(observe);
        // Plain reader aliases must be gone before the child's try_unwrap.
        // Exact bound items remain retained until transfer/invalidation above.
        self.timer_recorder = None;
        self.recorder.recorder = None;
        self.supervisor
            .recover_exited(&self.settings, &self.authority, &mut self.orphan);
        if self.child_result.is_none() && self.supervisor.is_finished() {
            observe(OwnerPoint::BeforeChildJoin);
            let result = self.supervisor.stop_and_join(Duration::ZERO);
            self.child_result = Some(result.clone()); // BEFORE any hook/unwind.
            if let (Some(completion), Err(reason)) = (self.completion.as_ref(), &result) {
                completion.record_failure(
                    crate::observation_pipeline::completion::BoundedFailure::new(reason),
                );
            }
            self.failures.record(result);
            observe(OwnerPoint::AfterChildJoin);
        }
        macro_rules! gate {
            ($name:ident, $value:expr) => {{
                let value = $value;
                #[cfg(test)]
                let value =
                    super::shutdown_spec::note_gate(super::shutdown_spec::WaitGate::$name, value);
                value
            }};
        }
        gate!(ChildResult, self.child_result.is_some())
            && gate!(RecoveryComplete, self.supervisor.recovery_complete())
            && gate!(Quiescent, self.authority.is_quiescent())
            && gate!(Publishers, publishers_finished)
            && gate!(OrdinaryEmpty, ordinary_empty)
            && gate!(Losses, losses_drained)
            && gate!(AuditEmpty, self.audit.pending() == 0)
            && gate!(CurrentAuditEmpty, self.current_audit.is_none())
    }
}
