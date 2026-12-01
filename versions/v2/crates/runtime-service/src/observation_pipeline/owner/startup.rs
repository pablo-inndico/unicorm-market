#[cfg(all(test, unix))]
#[path = "queue_witness.rs"]
mod queue_witness;
use super::state::OwnerState;
use crate::observation_pipeline::{
    cleanup::{ActorMonitor, SlotLease},
    completion::{BoundedFailure, OwnerCompletion},
    family_state::initial_families,
    ingress::{BoundLossDrain, ObservationIngress, ObservationReceiver},
    linked_recorder_supervisor::{
        LinkedRecorderSnapshot, LinkedRecorderSupervisor, finalization::FailureSummary,
    },
    mapper::ObservationWorkItem,
    open_interest_audit::HistoricalAuditItem,
    open_interest_owner::OpenInterestOwner,
    owner_context::ObservationOwnerContext,
    reference_owner::ReferenceOwner,
    rpi_trade::RpiTradeState,
    status::ObservationCache,
};
use std::{
    any::Any,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use v2_market_observation::FamilySnapshot;
use v2_runtime_core::SharedSettingsSnapshot;

pub(in crate::observation_pipeline) struct OwnerInputs {
    pub(in crate::observation_pipeline) top_position_access:
        crate::observation_pipeline::top_position_source::access::SharedAccess,
    pub(in crate::observation_pipeline) top_account_access:
        crate::observation_pipeline::top_account_source::access::SharedAccess,
    pub(in crate::observation_pipeline) receiver: ObservationReceiver,
    pub(in crate::observation_pipeline) ingress: ObservationIngress,
    pub(in crate::observation_pipeline) settings: SharedSettingsSnapshot,
    pub(in crate::observation_pipeline) cache: ObservationCache,
    pub(in crate::observation_pipeline) context: ObservationOwnerContext,
    pub(in crate::observation_pipeline) completion: Arc<OwnerCompletion>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StartupPoint {
    DomainsReady,
    ChildStored,
    SnapshotStored,
    OwnerStored,
}

/// Partial construction and every acquired native facade remain outside catch.
/// The original receiver is not moved into a fallible domain constructor.
pub(super) struct Startup {
    pub(super) inputs: Option<OwnerInputs>,
    pub(super) child: Option<SlotLease>,
    pub(super) child_monitor: ActorMonitor,
    pub(super) running: Arc<AtomicBool>,
    pub(super) completion: Arc<OwnerCompletion>,
    pub(super) supervisor: Option<LinkedRecorderSupervisor>,
    pub(super) orphan:
        Option<crate::observation_pipeline::linked_recorder_supervisor::ExitedSupervisorRecovery>,
    pub(super) snapshot: Option<LinkedRecorderSnapshot>,
    pub(super) families: Option<Vec<FamilySnapshot>>,
    pub(super) rpi: Option<RpiTradeState>,
    pub(super) liquidation: Option<super::liquidation::LiquidationOwner>,
    pub(super) reference: Option<ReferenceOwner>,
    pub(super) interest: Option<OpenInterestOwner>,
    pub(super) owner: Option<OwnerState>,
    pub(super) current: Option<ObservationWorkItem>,
    pub(super) current_audit: Option<HistoricalAuditItem>,
    pub(super) losses: Option<BoundLossDrain>,
    pub(super) loss_cursor: usize,
    pub(super) loss_in_flight: bool,
    pub(super) failures: FailureSummary,
    pub(super) disposal_failed: bool,
    pub(super) failed: bool,
    pub(super) panic: Option<ManuallyDrop<Box<dyn Any + Send>>>,
    pub(super) shutdown_started: Option<Instant>,
    pub(super) deadline_reported: bool,
}

impl Startup {
    pub(super) fn new(inputs: OwnerInputs, child: SlotLease, running: Arc<AtomicBool>) -> Self {
        Self {
            completion: inputs.completion.clone(),
            child_monitor: child.monitor(),
            inputs: Some(inputs),
            child: Some(child),
            running,
            supervisor: None,
            orphan: None,
            snapshot: None,
            families: None,
            rpi: None,
            liquidation: None,
            reference: None,
            interest: None,
            owner: None,
            current: None,
            current_audit: None,
            losses: None,
            loss_cursor: 0,
            loss_in_flight: false,
            failures: FailureSummary::default(),
            disposal_failed: false,
            failed: false,
            panic: None,
            shutdown_started: None,
            deadline_reported: false,
        }
    }

    pub(super) fn execute(&mut self, observe: &mut impl FnMut(StartupPoint)) -> Result<(), String> {
        if !self.failed && self.owner.is_none() {
            match catch_unwind(AssertUnwindSafe(|| self.initialize(observe))) {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => self.fail(reason, None),
                Err(payload) => self.fail(
                    "observation owner startup panicked".to_owned(),
                    Some(payload),
                ),
            }
        }
        if let Some(owner) = self.owner.as_mut() {
            #[cfg(all(test, unix))]
            let diagnostic_settings = owner.settings.clone();
            #[cfg(all(test, unix))]
            owner.drive(&mut |point| queue_witness::observe(&diagnostic_settings, point));
            #[cfg(not(all(test, unix)))]
            owner.drive(&mut |_| {});
            return std::mem::take(&mut owner.failures).finish();
        }
        loop {
            if !self.disposal_failed {
                match catch_unwind(AssertUnwindSafe(|| self.recover_partial_step())) {
                    Ok(true) => return std::mem::take(&mut self.failures).finish(),
                    Ok(false) => {}
                    Err(payload) => self.fail(
                        "observation startup recovery panicked".to_owned(),
                        Some(payload),
                    ),
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn initialize(&mut self, observe: &mut impl FnMut(StartupPoint)) -> Result<(), String> {
        let input = self.inputs.as_ref().expect("retained startup inputs");
        self.families = Some(initial_families(&input.settings));
        self.rpi = Some(RpiTradeState::new(&input.settings));
        self.liquidation = Some(super::liquidation::LiquidationOwner::new(
            &input.settings,
            input.ingress.liquidation_loss(),
        ));
        self.reference = Some(
            ReferenceOwner::new(&input.settings)
                .map_err(|error| format!("reference owner initialization failed: {error:?}"))?,
        );
        self.interest = Some(OpenInterestOwner::new(
            &input.settings,
            input.context.current_open_interest_status.clone(),
            input.context.history_supervisor.clone(),
            input.context.audit_ingress.clone(),
        ));
        observe(StartupPoint::DomainsReady);
        let input = self.inputs.as_ref().unwrap();
        self.supervisor = Some(LinkedRecorderSupervisor::start_reserved(
            input.context.recording_root.clone(),
            input.settings.clone(),
            input.context.base_recorder_status.clone(),
            input.context.capture_authority.clone(),
            self.child.take().expect("sole reserved child role"),
        ));
        observe(StartupPoint::ChildStored);
        self.snapshot = Some(self.supervisor.as_ref().unwrap().initial_snapshot());
        observe(StartupPoint::SnapshotStored);
        let processing = super::continuation::fresh_clock();
        // All potentially fallible initialization finished while inputs stayed
        // retained. The following moves contain no callbacks or allocations.
        let input = self.inputs.take().unwrap();
        let snapshot = self.snapshot.take().unwrap();
        let last_recorder = (
            snapshot.state,
            snapshot
                .recorder
                .as_ref()
                .map_or(0, |r| Arc::as_ptr(r) as usize),
        );
        self.owner = Some(OwnerState {
            top_position:
                crate::observation_pipeline::top_position_owner::TopPositionOwner::with_access(
                    &input.settings,
                    input.top_position_access,
                ),
            top_account:
                crate::observation_pipeline::top_account_owner::TopAccountOwner::with_access(
                    &input.settings,
                    input.top_account_access,
                ),
            positioning: crate::observation_pipeline::positioning_owner::PositioningOwner::new(
                &input.settings,
            ),
            processing,
            receiver: input.receiver,
            ingress: input.ingress,
            settings: input.settings,
            cache: input.cache,
            running: self.running.clone(),
            families: self.families.take().unwrap(),
            rpi_trade: self.rpi.take().unwrap(),
            liquidation: self.liquidation.take().unwrap(),
            reference: self.reference.take().unwrap(),
            open_interest: self.interest.take().unwrap(),
            supervisor: self.supervisor.take().unwrap(),
            orphan: None,
            recorder: snapshot,
            authority: input.context.capture_authority,
            audit: input.context.audit_receiver,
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
            completion: Some(input.completion),
            #[cfg(test)]
            publication_attempts: 0,
        });
        observe(StartupPoint::OwnerStored);
        Ok(())
    }

    pub(super) fn fail(&mut self, reason: String, payload: Option<Box<dyn Any + Send>>) {
        self.failed = true;
        self.completion.record_failure(BoundedFailure::new(&reason));
        self.running.store(false, Ordering::Release);
        if let Some(owner) = self.owner.as_mut() {
            if let Some(payload) = payload {
                owner.recover_panic(payload, &reason);
            } else {
                owner.recover_panic(Box::new(()), &reason);
            }
            return;
        }
        self.panic = payload.map(ManuallyDrop::new);
        self.failures.record(Err(reason.clone()));
        if let Some(input) = self.inputs.as_ref() {
            input.ingress.close();
            input.context.capture_authority.fail_owner(
                crate::observation_pipeline::lifecycle::enabled_mask(&input.settings),
            );
        }
        if let Some(supervisor) = self.supervisor.as_ref() {
            supervisor.request_stop();
        }
        if let Some(child) = self.child.take() {
            child.cancel(Err(BoundedFailure::new(&reason)));
        }
        self.snapshot = None;
        self.invalidate_partial();
        if let Some(payload) = self.panic.take()
            && let Err(secondary) =
                catch_unwind(AssertUnwindSafe(|| drop(ManuallyDrop::into_inner(payload))))
        {
            self.panic = Some(ManuallyDrop::new(secondary));
            self.disposal_failed = true;
        }
    }
}
