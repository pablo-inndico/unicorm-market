use super::{
    binding::bound_recorder_state,
    state::{OwnerPoint, OwnerState},
    timer::persist_reference_timer,
};
use crate::observation_pipeline::family_state::{apply_family_state, refresh_freshness};
#[cfg(test)]
use crate::observation_pipeline_spec::processing_timing_spec::actual_owner::{self as diag, Unit};
use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
use v2_market_dataset::ObservationAdmission;
use v2_market_observation::{ObservationFamily, RpiReducerOutcome};

#[derive(Clone, Copy, Eq, PartialEq)]
enum ProcessingDisposition {
    Continue,
    SkipPublication,
}

impl OwnerState {
    pub(super) fn run(&mut self, observe: &mut impl FnMut(OwnerPoint)) {
        self.publish();
        loop {
            observe(OwnerPoint::LoopStart);
            if !self.running.load(Ordering::Acquire) {
                self.ingress.close();
            }
            if self.ingress.is_closed() {
                self.note_shutdown_wait();
            }
            self.supervisor.refresh_snapshot(&mut self.recorder);
            let identity = (
                self.recorder.state,
                self.recorder
                    .recorder
                    .as_ref()
                    .map_or(0, |r| Arc::as_ptr(r) as usize),
            );
            if identity != self.last_recorder {
                self.last_recorder = identity;
                self.dirty = true;
            }
            self.sync_audit_totals_unit();
            self.apply_audit(observe);
            self.audit
                .mark_poisoned_recorder(self.recorder.recorder.as_deref());
            if !self.ingress.is_closed()
                && self.last_refresh.elapsed() >= Duration::from_millis(100)
            {
                let now_us = crate::now_us();
                self.refresh_unit(now_us, observe);
            }
            self.service_continuation_export();
            // This observation must precede the empty receiver check. Work
            // admitted by the final gate lease cannot be missed at shutdown.
            let publishers_finished = self.ingress.publishers_finished();
            self.current = self.receiver.try_next();
            if self.current.is_none() {
                let losses_drained = self.drain_losses(observe);
                if self.dirty && self.last_publish.elapsed() >= Duration::from_millis(10) {
                    self.publish();
                }
                if publishers_finished && losses_drained && self.audit.pending() == 0 {
                    if self.dirty {
                        self.publish();
                    }
                    return;
                }
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let disposition = self.process_current_unit(observe);
            if disposition == ProcessingDisposition::SkipPublication {
                continue;
            }
            if self.dirty && self.last_publish.elapsed() >= Duration::from_millis(10) {
                self.publish();
            }
        }
    }

    fn sync_audit_totals_unit(&mut self) {
        #[cfg(test)]
        let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Totals, None);
        let ticket = super::continuation::begin(&mut self.processing);
        self.open_interest.sync_audit_totals(
            self.audit.accepted(),
            self.audit.dropped(),
            self.audit.unbound(),
        );
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
    }

    fn refresh_unit(&mut self, now_us: u64, observe: &mut impl FnMut(OwnerPoint)) {
        #[cfg(test)]
        let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Timer, None);
        let ticket = super::continuation::begin(&mut self.processing);
        refresh_freshness(
            &mut self.families,
            now_us,
            self.settings.candidate().stale_after_us,
        );
        self.rpi_trade
            .refresh_stale(now_us, self.settings.candidate().stale_after_us);
        self.open_interest.refresh(now_us);
        self.positioning.refresh(now_us, &mut self.families);
        self.timer_active = true;
        self.timer_recorder = self.recorder.recorder.clone();
        self.liquidation.refresh(now_us);
        observe(OwnerPoint::BeforeTimer);
        self.liquidation
            .persist_timer(self.timer_recorder.as_deref());
        persist_reference_timer(
            &mut self.reference,
            now_us,
            self.timer_recorder.as_deref(),
            &self.settings,
        );
        observe(OwnerPoint::AfterTimer);
        self.timer_active = false;
        self.timer_recorder = None;
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
        self.drain_losses(observe);
        self.dirty = true;
        self.last_refresh = Instant::now();
    }

    fn process_current_unit(
        &mut self,
        observe: &mut impl FnMut(OwnerPoint),
    ) -> ProcessingDisposition {
        #[cfg(test)]
        let diagnostic = diag::begin(
            &self.settings,
            &self.processing,
            Unit::Ordinary,
            self.current.as_ref().map(|v| {
                (
                    v.observation.header.family,
                    v.observation.header.sample.provider_sequence,
                )
            }),
        );
        observe(OwnerPoint::OrdinaryPopped);
        let ticket = super::continuation::begin(&mut self.processing);
        observe(OwnerPoint::BeforeOrdinary);
        let disposition = self.process_current();
        observe(OwnerPoint::AfterOrdinary);
        self.current = None;
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
        #[cfg(test)]
        self.cache
            .note_ordinary_for_test(&self.settings, &self.processing);
        disposition
    }

    fn process_current(&mut self) -> ProcessingDisposition {
        let item = self.current.as_ref().expect("retained ordinary work");
        let queue_age_us = crate::observation_pipeline::mapper::monotonic_now_us()
            .saturating_sub(item.admitted_at_us);
        let processing_started = Instant::now();
        let item_recorder = item.capture_binding.recorder();
        let item_recorder_state = bound_recorder_state(item_recorder, &self.settings);
        let open_interest_work =
            self.open_interest
                .apply(item, crate::now_us(), item_recorder, item_recorder_state);
        if !open_interest_work.continue_pipeline {
            self.dirty = true;
            return ProcessingDisposition::SkipPublication;
        }
        let rpi_outcome = self.rpi_trade.apply(item);
        let rpi_updated = matches!(
            rpi_outcome,
            Some(RpiReducerOutcome::Applied | RpiReducerOutcome::AppliedOverflow)
        );
        if matches!(
            rpi_outcome,
            Some(
                RpiReducerOutcome::RejectedInvalid
                    | RpiReducerOutcome::RejectedOrder
                    | RpiReducerOutcome::RejectedGeneration
            )
        ) {
            return ProcessingDisposition::SkipPublication;
        }
        if !self
            .liquidation
            .apply_and_record(item, crate::now_us(), item_recorder)
        {
            return ProcessingDisposition::SkipPublication;
        }
        let index = if item.observation.header.family == ObservationFamily::GlobalAccountRatio {
            self.positioning
                .apply_and_record(item, crate::now_us(), &mut self.families)
        } else {
            apply_family_state(&mut self.families, item, &self.settings)
        };
        let Some(index) = index else {
            return ProcessingDisposition::SkipPublication;
        };
        if rpi_updated {
            self.families[index].coverage = self.rpi_trade.coverage();
        }
        let reference_admitted_at_us = crate::now_us();
        let reference_update = self
            .reference
            .apply(item.observation, reference_admitted_at_us)
            .unwrap_or_else(|error| {
                debug_assert!(
                    false,
                    "reference owner rejected accepted input: {error:?}; clock_argument_us={reference_admitted_at_us}; attempted_admission_us={}; retained_admission={:?}; sample={:?}",
                    reference_admitted_at_us.max(item.observation.header.sample.receive_time_us),
                    self.reference.snapshot().and_then(|snapshot| snapshot.latest_admission),
                    item.observation.header.sample,
                );
                None
            });
        let processing_us = processing_started.elapsed().as_micros() as u64;
        if let Some(recorder) = item_recorder.filter(|_| {
            !matches!(
                item.observation.header.family,
                ObservationFamily::ForcedLiquidation | ObservationFamily::GlobalAccountRatio
            )
        }) {
            let outcome = if let Some(context) = open_interest_work.context {
                recorder.try_record_open_interest(
                    item.observation,
                    open_interest_work.metrics,
                    context,
                    item.settings.clone(),
                )
            } else {
                recorder.try_record_with_context_lazy(
                    reference_update.map_or(item.observation, |update| update.observation),
                    item.settings.clone(),
                    reference_update.map(|update| update.context),
                    || {
                        if rpi_updated {
                            self.rpi_trade.metrics().into()
                        } else {
                            Box::new([])
                        }
                    },
                )
            };
            debug_assert!(matches!(
                outcome,
                ObservationAdmission::Accepted
                    | ObservationAdmission::Full
                    | ObservationAdmission::Disconnected
                    | ObservationAdmission::Unavailable
            ));
        }
        let family = &mut self.families[index];
        family.telemetry.queue_age_us = queue_age_us;
        family.telemetry.queue_age_max_us = family.telemetry.queue_age_max_us.max(queue_age_us);
        family.telemetry.processing_latency_us = processing_us;
        family.telemetry.processing_latency_max_us = family
            .telemetry
            .processing_latency_max_us
            .max(processing_us);
        debug_assert!(Arc::ptr_eq(&item.settings, &self.settings));
        self.dirty = true;
        ProcessingDisposition::Continue
    }
}

#[cfg(test)]
#[path = "continuation_spec.rs"]
mod continuation_spec;

#[cfg(all(test, unix))]
#[path = "service_cost_spec.rs"]
mod service_cost_spec;

#[cfg(test)]
#[path = "liquidation/flow_spec.rs"]
mod liquidation_flow_spec;
#[cfg(test)]
#[path = "liquidation/record_flow_spec.rs"]
mod liquidation_record_flow_spec;

#[cfg(test)]
#[path = "liquidation/validation_fixture.rs"]
mod liquidation_validation;
#[cfg(test)]
#[path = "../positioning_owner_spec.rs"]
mod positioning_flow_spec;
