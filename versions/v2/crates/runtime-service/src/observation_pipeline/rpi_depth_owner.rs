use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use v2_market_dataset::RpiDepthQualityRecord;
use v2_market_observation::{
    RpiDepthApplyOutcome, RpiDepthBook, RpiDepthBookSnapshot, RpiDepthLossLineage,
    RpiDepthQualitySnapshot,
};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    rpi_depth_ingress::{RpiDepthIngressOutcome, RpiDepthReceiver},
    rpi_depth_mapper::payload_generation,
    rpi_depth_operational::RpiDepthOperationalState,
    rpi_depth_recorder::{RpiDepthRecorderContext, RpiDepthRecorderLink},
    rpi_depth_runtime_lifecycle::{apply_plan, restart_if_requested},
    rpi_depth_source::RpiDepthSourceSink,
    rpi_depth_status::RpiDepthStateCache,
    rpi_depth_supervisor::{
        RpiDepthPlan, RpiDepthPlanReceiver, RpiDepthTransport, RpiDepthTransportFactory,
        RpiDepthTransportStatus,
    },
};

const MAX_SOURCE_POLL_PER_TURN: usize = 64;

pub(super) struct RpiDepthRuntimeOwner {
    settings: SharedSettingsSnapshot,
    sink: RpiDepthSourceSink,
    receiver: RpiDepthReceiver,
    book: RpiDepthBook,
    latest_loss: Option<RpiDepthLossLineage>,
    pub(super) generation_high_water: u64,
    revoked_generation_floor: Option<u64>,
    restart_requested: bool,
    recovering: bool,
    recovery_count: u64,
    transport_failure_reason: Option<Arc<str>>,
    operational: RpiDepthOperationalState,
    recorder: RpiDepthRecorderLink,
}

impl RpiDepthRuntimeOwner {
    #[cfg(test)]
    fn new(settings: SharedSettingsSnapshot) -> Self {
        Self::with_recorder(settings, RpiDepthRecorderContext::bypassed())
    }

    pub(super) fn with_recorder(
        settings: SharedSettingsSnapshot,
        recorder_context: RpiDepthRecorderContext,
    ) -> Self {
        let (sink, receiver) = RpiDepthSourceSink::bounded(settings.clone());
        Self {
            settings,
            sink,
            receiver,
            book: RpiDepthBook::new(1_000).expect("fixed RPI L1000 bound"),
            latest_loss: None,
            generation_high_water: 0,
            revoked_generation_floor: None,
            restart_requested: false,
            recovering: false,
            recovery_count: 0,
            transport_failure_reason: None,
            operational: RpiDepthOperationalState::default(),
            recorder: RpiDepthRecorderLink::new(recorder_context),
        }
    }

    pub(super) fn rotate_settings(&mut self, settings: SharedSettingsSnapshot, rebuild_lane: bool) {
        self.drain();
        self.settings = settings.clone();
        if rebuild_lane {
            let (sink, receiver) = RpiDepthSourceSink::bounded(settings);
            self.sink = sink;
            self.receiver = receiver;
        } else {
            self.sink.update_settings(settings);
        }
    }

    fn pump(&mut self, transport: &dyn RpiDepthTransport) {
        if let Some(status) = transport.try_status() {
            self.observe_transport(status);
        }
        self.recorder.tick(&self.settings);
        for _ in 0..MAX_SOURCE_POLL_PER_TURN {
            let Some(payload) = transport.poll() else {
                break;
            };
            let generation = payload_generation(&payload);
            match self.sink.try_publish(payload) {
                Ok(RpiDepthIngressOutcome::Accepted) => {}
                Ok(RpiDepthIngressOutcome::Full | RpiDepthIngressOutcome::Disconnected)
                | Err(_) => {
                    self.revoke_generation(generation);
                    break;
                }
            }
        }
        if !self.recorder.ready(&self.settings) {
            return;
        }
        self.drain();
    }

    fn drain(&mut self) {
        let losses = self.sink.ingress().take_losses();
        for boundary in losses {
            let loss = boundary.lineage;
            let recorded = self.recorder.record_loss(
                loss,
                boundary.identity,
                boundary.grid,
                boundary.grid_provenance,
                &self.settings,
            );
            self.note_loss(loss);
            if !recorded {
                self.restart_requested = true;
            }
        }
        while let Some(item) = self.receiver.try_next() {
            #[cfg(all(test, unix))]
            let _timing =
                crate::observation_pipeline_spec::processing_timing_spec::all_owner::rpi_begin(
                    &item,
                );
            if !Arc::ptr_eq(&item.settings, &self.settings) {
                self.restart_requested = true;
                self.recovering = true;
                continue;
            }
            let observation = item.observation;
            let identity = observation.identity();
            let generation = identity.source_generation;
            self.generation_high_water = self.generation_high_water.max(generation);
            if self
                .revoked_generation_floor
                .is_some_and(|floor| generation <= floor)
            {
                continue;
            }
            let outcome = self.book.apply_ref(&observation);
            match outcome {
                RpiDepthApplyOutcome::AppliedSnapshot | RpiDepthApplyOutcome::AppliedDelta => {
                    self.operational.observe(&observation);
                    if matches!(outcome, RpiDepthApplyOutcome::AppliedSnapshot) {
                        self.recovering = false;
                    }
                    let ordinal = observation.apply_ordinal();
                    if !self
                        .recorder
                        .record_observation(observation, &self.settings)
                    {
                        continue;
                    }
                    let measured_at_us = crate::now_us();
                    let quality = self.quality(measured_at_us, None);
                    let _ = self.recorder.record_quality(
                        RpiDepthQualityRecord {
                            identity,
                            measured_at_us,
                            apply_ordinal: ordinal,
                            quality,
                        },
                        &self.settings,
                    );
                }
                RpiDepthApplyOutcome::StaleGeneration => {}
                RpiDepthApplyOutcome::Rejected(loss) => {
                    let _ =
                        self.recorder
                            .record_observation_loss(loss, &observation, &self.settings);
                    self.note_loss(loss);
                }
            }
        }
    }

    fn note_loss(&mut self, loss: RpiDepthLossLineage) {
        self.latest_loss = Some(loss);
        self.revoke_generation(loss.source_generation);
        self.recovery_count = self.recovery_count.saturating_add(1);
    }

    fn revoke_generation(&mut self, generation: u64) {
        self.revoked_generation_floor = Some(
            self.revoked_generation_floor
                .map_or(generation, |floor| floor.max(generation)),
        );
        self.restart_requested = true;
        self.recovering = true;
        self.generation_high_water = self.generation_high_water.max(generation);
    }
    pub(super) fn take_restart_request(&mut self) -> bool {
        std::mem::take(&mut self.restart_requested)
    }
    pub(super) fn set_transport_failure(&mut self, reason: impl Into<Arc<str>>) {
        self.transport_failure_reason = Some(reason.into());
    }
    pub(super) fn clear_transport_failure(&mut self) {
        self.transport_failure_reason = None;
    }
    fn observe_transport(&mut self, status: RpiDepthTransportStatus) {
        self.generation_high_water = self.generation_high_water.max(status.generation);
        self.recovery_count = self.recovery_count.max(status.recoveries);
        self.transport_failure_reason = status.failure_reason;
    }
    fn snapshot(&self) -> Option<RpiDepthBookSnapshot> {
        (!self.recovering).then(|| self.book.snapshot()).flatten()
    }
    fn quality(&self, now_us: u64, normal_receive_time_us: Option<u64>) -> RpiDepthQualitySnapshot {
        super::rpi_depth_status::assess(
            &self.settings,
            self.book.snapshot(),
            self.recovering,
            self.latest_loss,
            self.generation_high_water,
            self.recovery_count,
            self.transport_failure_reason.is_some(),
            now_us,
            normal_receive_time_us,
        )
    }
}
pub(super) fn supervise(
    receiver: &mut RpiDepthPlanReceiver,
    factory: Arc<dyn RpiDepthTransportFactory>,
    running: &AtomicBool,
    applied_revision: &AtomicU64,
    cache: RpiDepthStateCache,
    recorder_context: RpiDepthRecorderContext,
) {
    let mut active_plan: Option<RpiDepthPlan> = None;
    let mut transport: Option<Box<dyn RpiDepthTransport>> = None;
    let mut owner: Option<RpiDepthRuntimeOwner> = None;
    while running.load(Ordering::Acquire) {
        if let Some(plan) = receiver.try_latest() {
            apply_plan(
                &mut active_plan,
                &mut transport,
                &mut owner,
                plan,
                factory.as_ref(),
                &recorder_context,
            );
            if let Some(plan) = active_plan.as_ref() {
                applied_revision.store(plan.revision(), Ordering::Release);
            }
        }
        if let (Some(transport), Some(owner)) = (transport.as_ref(), owner.as_mut()) {
            owner.pump(transport.as_ref());
        }
        restart_if_requested(
            active_plan.as_ref(),
            &mut transport,
            owner.as_mut(),
            factory.as_ref(),
        );
        if let Some(owner) = owner.as_ref() {
            let book = owner.snapshot();
            let snapshot = owner.operational.snapshot(
                &owner.settings,
                owner.transport_failure_reason.clone(),
                book,
                owner.quality(crate::now_us(), None),
                owner.sink.ingress().snapshot(),
                owner.recorder.pressure(),
            );
            let _ = cache.try_publish(snapshot);
        }
        thread::sleep(Duration::from_millis(1));
    }
    if let Some(mut transport) = transport {
        transport.stop();
    }
    if let Some(mut owner) = owner {
        owner.recorder.shutdown();
    }
}
#[cfg(test)]
#[path = "rpi_depth_owner_pressure_spec.rs"]
mod pressure_spec;
#[cfg(test)]
#[path = "rpi_depth_owner_spec.rs"]
mod spec;
