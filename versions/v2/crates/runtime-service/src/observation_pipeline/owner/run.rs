use super::continuation;
#[cfg(all(test, unix))]
use crate::observation_pipeline_spec::processing_timing_spec::queue_owner as queue_probe;
#[path = "run_totals.rs"]
mod totals;
use super::{
    binding::bound_recorder_state,
    state::{OwnerPoint, OwnerState},
    timer::persist_reference_timer,
};
use crate::observation_pipeline::family_state::refresh_freshness_for_settings;
#[cfg(test)]
use crate::observation_pipeline_spec::processing_timing_spec::actual_owner::{self as diag, Unit};
#[cfg(all(test, unix))]
use crate::observation_pipeline_spec::processing_timing_spec::body_owner::{
    self as bodydiag, Phase,
};
#[cfg(test)]
use std::thread;
use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
#[path = "recording.rs"]
mod recording;
use v2_market_observation::{ObservationFamily, RpiReducerOutcome};
#[derive(Clone, Copy, Eq, PartialEq)]
enum ProcessingDisposition {
    Continue,
    SkipPublication,
}
impl OwnerState {
    pub(super) fn run(&mut self, observe: &mut impl FnMut(OwnerPoint)) {
        self.receiver.bind_owner().expect("bound observation owner");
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
                self.receiver.wait_idle().expect("bound observation owner");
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

    fn refresh_unit(&mut self, now_us: u64, observe: &mut impl FnMut(OwnerPoint)) {
        #[cfg(test)]
        let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Timer, None);
        let ticket = super::continuation::begin(&mut self.processing);
        refresh_freshness_for_settings(&mut self.families, now_us, &self.settings);
        self.rpi_trade
            .refresh_stale(now_us, self.settings.candidate().stale_after_us);
        self.open_interest.refresh(now_us);
        self.positioning.refresh(now_us, &mut self.families);
        self.top_account.refresh(now_us, &mut self.families);
        self.top_position.refresh(now_us, &mut self.families);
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
        #[cfg(all(test, unix))]
        bodydiag::complete(&self.processing);
        #[cfg(test)]
        self.cache
            .note_ordinary_for_test(&self.settings, &self.processing);
        disposition
    }
    fn process_current(&mut self) -> ProcessingDisposition {
        let item = self.current.as_ref().expect("retained ordinary work");
        let queue_observed_at_us = crate::observation_pipeline::mapper::monotonic_now_us();
        let queue_age_us = queue_observed_at_us.saturating_sub(item.admitted_at_us);
        #[cfg(all(test, unix))]
        queue_probe::age(item, queue_observed_at_us, queue_age_us);
        #[cfg(all(test, unix))]
        let body_witness = bodydiag::begin(&self.settings, item.observation, queue_age_us);
        let processing_started = Instant::now();
        #[cfg(all(test, unix))]
        let _body_guard =
            crate::observation_pipeline_spec::processing_timing_spec::all_owner::ordinary_guard(
                processing_started,
                item.capture_binding.recorder().is_some(),
                item.capture_binding.failure_reason(),
            );
        let item_recorder = item.capture_binding.recorder();
        let item_recorder_state = bound_recorder_state(item_recorder, &self.settings);
        let open_interest_work =
            self.open_interest
                .apply(item, crate::now_us(), item_recorder, item_recorder_state);
        #[cfg(all(test, unix))]
        bodydiag::mark(&body_witness, Phase::OpenInterest);
        if !open_interest_work.continue_pipeline {
            self.dirty = true;
            return ProcessingDisposition::SkipPublication;
        }
        // The USD-M metric owner must not consume another market's raw fact.
        let rpi_outcome = if item.observation.header.sample.source.market_family
            == v2_market_observation::MarketFamily::UsdM
        {
            self.rpi_trade.apply(item)
        } else {
            None
        };
        #[cfg(all(test, unix))]
        bodydiag::mark(&body_witness, Phase::Rpi);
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
        #[cfg(all(test, unix))]
        bodydiag::mark(&body_witness, Phase::Liquidation);
        let index = if item.observation.header.family == ObservationFamily::GlobalAccountRatio {
            self.positioning
                .apply_and_record(item, crate::now_us(), &mut self.families)
        } else if item.observation.header.family == ObservationFamily::TopTraderAccountRatio {
            self.top_account
                .apply_and_record(item, crate::now_us(), &mut self.families)
        } else if item.observation.header.family == ObservationFamily::TopTraderPositionRatio {
            self.top_position
                .apply_and_record(item, crate::now_us(), &mut self.families)
        } else {
            self.receiver
                .apply_family_state(&mut self.families, item, &self.settings)
        };
        let Some(index) = index else {
            return ProcessingDisposition::SkipPublication;
        };
        if item.observation.header.family == ObservationFamily::ExecutedTrade {
            self.rpi_trade.facts.commit(item);
        }
        #[cfg(all(test, unix))]
        bodydiag::mark(&body_witness, Phase::Family);
        if rpi_updated {
            self.families[index].coverage = self.rpi_trade.coverage();
        }
        let reference_admitted_at_us = crate::now_us();
        let reference_update = if item.observation.header.sample.source.market_family
            == v2_market_observation::MarketFamily::CoinM
        {
            None
        } else {
            self
            .reference
            .apply_item(item, reference_admitted_at_us)
            .unwrap_or_else(|error| {
                debug_assert!(
                    false,
                    "reference owner rejected accepted input: {error:?}; clock_argument_us={reference_admitted_at_us}; attempted_admission_us={}; retained_admission={:?}; sample={:?}",
                    reference_admitted_at_us.max(item.observation.header.sample.receive_time_us),
                    self.reference.snapshot().and_then(|snapshot| snapshot.latest_admission),
                    item.observation.header.sample,
                );
                None
            })
        };
        #[cfg(all(test, unix))]
        bodydiag::mark(&body_witness, Phase::Reference);
        let processing_us = processing_started.elapsed().as_micros() as u64;
        #[cfg(all(test, unix))]
        bodydiag::end(&body_witness, processing_us);
        recording::persist(
            item,
            &self.rpi_trade,
            rpi_outcome,
            reference_update,
            open_interest_work,
        );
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
include!("run_spec_modules.rs");
