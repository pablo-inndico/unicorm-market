#[cfg(test)]
use crate::observation_pipeline::{
    family_state::initial_families, owner_context::ObservationOwnerContext,
};
use crate::observation_pipeline::{
    ingress::{BoundLossDrain, ObservationIngress, ObservationReceiver},
    linked_recorder_supervisor::{
        LinkedRecorderSnapshot, LinkedRecorderState, LinkedRecorderSupervisor,
        finalization::FailureSummary,
    },
    mapper::ObservationWorkItem,
    open_interest_audit::{
        CaptureBindingAuthority, HistoricalAuditItem, OpenInterestAuditReceiver,
    },
    open_interest_owner::OpenInterestOwner,
    reference_owner::ReferenceOwner,
    rpi_trade::RpiTradeState,
    status::ObservationCache,
};
#[cfg(test)]
use crate::observation_pipeline_spec::processing_timing_spec::actual_owner::{self as diag, Unit};
use std::{
    any::Any,
    mem::ManuallyDrop,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};
use v2_market_dataset::ObservationRecorderSet;
use v2_market_observation::FamilySnapshot;
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OwnerPoint {
    LoopStart,
    OrdinaryPopped,
    BeforeOrdinary,
    AfterOrdinary,
    AuditPopped,
    BeforeAudit,
    AfterAudit,
    BeforeTimer,
    AfterTimer,
    BeforeLoss,
    AfterLoss,
    BeforeChildJoin,
    AfterChildJoin,
}

/// All domain resources and in-flight bindings live outside both unwind
/// boundaries. One loss batch replaces the former loop-local bounded batch.
pub(super) struct OwnerState {
    pub(super) processing: Option<v2_market_observation::continuation::ProcessingClock>,
    pub(super) receiver: ObservationReceiver,
    pub(super) ingress: ObservationIngress,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) cache: ObservationCache,
    pub(super) running: Arc<AtomicBool>,
    pub(super) families: Vec<FamilySnapshot>,
    pub(super) rpi_trade: RpiTradeState,
    pub(super) liquidation: super::liquidation::LiquidationOwner,
    pub(super) reference: ReferenceOwner,
    pub(super) open_interest: OpenInterestOwner,
    pub(super) top_account: crate::observation_pipeline::top_account_owner::TopAccountOwner,
    pub(super) top_position: crate::observation_pipeline::top_position_owner::TopPositionOwner,
    pub(super) positioning: crate::observation_pipeline::positioning_owner::PositioningOwner,
    pub(super) supervisor: LinkedRecorderSupervisor,
    pub(super) orphan:
        Option<crate::observation_pipeline::linked_recorder_supervisor::ExitedSupervisorRecovery>,
    pub(super) recorder: LinkedRecorderSnapshot,
    pub(super) authority: CaptureBindingAuthority,
    pub(super) audit: OpenInterestAuditReceiver,
    pub(super) current: Option<ObservationWorkItem>,
    pub(super) current_audit: Option<HistoricalAuditItem>,
    pub(super) losses: Option<BoundLossDrain>,
    pub(super) loss_cursor: usize,
    pub(super) loss_in_flight: bool,
    pub(super) timer_active: bool,
    pub(super) timer_recorder: Option<Arc<ObservationRecorderSet>>,
    pub(super) last_recorder: (LinkedRecorderState, usize),
    pub(super) dirty: bool,
    /// Latest completed publication attempt; failed writes retain dirty for retry.
    pub(super) last_publish: Instant,
    pub(super) last_refresh: Instant,
    pub(super) failed: bool,
    pub(super) disposal_failed: bool,
    pub(super) panic: Option<ManuallyDrop<Box<dyn Any + Send>>>,
    pub(super) failures: FailureSummary,
    pub(super) shutdown_started: Option<Instant>,
    pub(super) deadline_reported: bool,
    pub(super) child_result: Option<Result<(), String>>,
    pub(super) completion: Option<Arc<crate::observation_pipeline::completion::OwnerCompletion>>,
    #[cfg(test)]
    pub(super) publication_attempts: u64,
}

impl OwnerState {
    #[cfg(test)]
    pub(super) fn new(
        receiver: ObservationReceiver,
        ingress: ObservationIngress,
        settings: SharedSettingsSnapshot,
        cache: ObservationCache,
        running: Arc<AtomicBool>,
        context: ObservationOwnerContext,
    ) -> Self {
        let ObservationOwnerContext {
            recording_root,
            base_recorder_status,
            current_open_interest_status,
            history_supervisor,
            audit_ingress,
            audit_receiver,
            capture_authority,
        } = context;
        let families = initial_families(&settings);
        let rpi_trade = RpiTradeState::new(&settings);
        let liquidation =
            super::liquidation::LiquidationOwner::new(&settings, ingress.liquidation_loss());
        let reference =
            ReferenceOwner::new(&settings).expect("validated Settings must create reference owner");
        let open_interest = OpenInterestOwner::new(
            &settings,
            current_open_interest_status,
            history_supervisor,
            audit_ingress,
        );
        let supervisor = LinkedRecorderSupervisor::start(
            recording_root,
            settings.clone(),
            base_recorder_status,
            capture_authority.clone(),
        );
        let recorder = supervisor.initial_snapshot();
        let positioning =
            crate::observation_pipeline::positioning_owner::PositioningOwner::new(&settings);
        let last_recorder = (
            recorder.state,
            recorder
                .recorder
                .as_ref()
                .map_or(0, |r| Arc::as_ptr(r) as usize),
        );
        let top_position =
            crate::observation_pipeline::top_position_owner::TopPositionOwner::new(&settings);
        let top_account =
            crate::observation_pipeline::top_account_owner::TopAccountOwner::new(&settings);
        Self {
            processing: super::continuation::fresh_clock(),
            receiver,
            ingress,
            settings,
            cache,
            running,
            families,
            rpi_trade,
            liquidation,
            reference,
            open_interest,
            top_account,
            top_position,
            positioning,
            supervisor,
            orphan: None,
            recorder,
            authority: capture_authority,
            audit: audit_receiver,
            current: None,
            current_audit: None,
            losses: None,
            loss_cursor: 0,
            loss_in_flight: false,
            timer_active: false,
            timer_recorder: None,
            last_recorder,
            dirty: true,
            last_publish: Instant::now(),
            last_refresh: Instant::now(),
            failed: false,
            disposal_failed: false,
            panic: None,
            failures: FailureSummary::default(),
            shutdown_started: None,
            deadline_reported: false,
            child_result: None,
            completion: None,
            #[cfg(test)]
            publication_attempts: 0,
        }
    }

    pub(super) fn publish(&mut self) {
        if self.failed {
            return;
        }
        #[cfg(all(test, unix))]
        super::run::incremental_cadence_spec::note_attempt();
        #[cfg(test)]
        let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Publication, None);
        let ticket = super::continuation::begin(&mut self.processing);
        #[cfg(test)]
        {
            self.publication_attempts += 1;
        }
        self.dirty = !super::publish::publish_owner_snapshot(
            &self.cache,
            &self.ingress,
            self.recorder.recorder.as_deref(),
            self.recorder.state,
            &self.settings,
            &self.families,
            &self.rpi_trade,
            &self.reference,
            &mut self.open_interest,
            &self.liquidation,
            &self.positioning,
            &self.top_account,
            &self.top_position,
        );
        self.last_publish = Instant::now();
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
    }

    pub(super) fn apply_audit(&mut self, observe: &mut impl FnMut(OwnerPoint)) {
        if self.current_audit.is_none() {
            self.current_audit = self.audit.try_next();
            if self.current_audit.is_some() {
                observe(OwnerPoint::AuditPopped);
            }
        }
        if let Some(item) = self.current_audit.as_mut() {
            #[cfg(test)]
            let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Audit, None);
            let ticket = super::continuation::begin(&mut self.processing);
            observe(OwnerPoint::BeforeAudit);
            self.open_interest.apply_audit_in_place(item);
            observe(OwnerPoint::AfterAudit);
            self.current_audit = None;
            self.dirty = true;
            super::continuation::finish(&mut self.processing, ticket);
            #[cfg(test)]
            diag::finish(diagnostic, &self.processing);
        }
    }

    pub(super) fn drain_losses(&mut self, observe: &mut impl FnMut(OwnerPoint)) -> bool {
        if self.losses.is_none() {
            self.losses = Some(self.ingress.take_bound_losses());
            self.loss_cursor = 0;
        }
        let drained = self.losses.as_ref().unwrap();
        #[cfg(test)]
        let diagnostic = (!drained.items.is_empty() || drained.poisoned_families != 0)
            .then(|| diag::begin(&self.settings, &self.processing, Unit::Loss, None))
            .flatten();
        let ticket = if !drained.items.is_empty() || drained.poisoned_families != 0 {
            super::continuation::begin(&mut self.processing)
        } else {
            None
        };
        if let Some(recorder) = self.recorder.recorder.as_ref() {
            for family in v2_market_observation::ObservationFamily::ALL {
                if drained.poisoned_families & (1 << (family.code() - 1)) != 0 {
                    recorder.mark_accounting_failed(family);
                }
            }
        }
        while let Some(item) = drained.items.get(self.loss_cursor) {
            observe(OwnerPoint::BeforeLoss);
            self.loss_in_flight = true;
            item.persist(drained.poisoned_families);
            observe(OwnerPoint::AfterLoss);
            self.loss_cursor += 1;
            self.loss_in_flight = false;
        }
        let complete = !drained.contended;
        self.losses = None;
        self.loss_cursor = 0;
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
        complete
    }
}
