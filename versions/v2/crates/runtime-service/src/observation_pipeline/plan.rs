use super::{
    cleanup::{ActorMonitor, ManagedActor},
    completion::{BoundedFailure, OwnerCompletion},
    ingress::ObservationIngress,
    open_interest_audit::OpenInterestAuditIngress,
};
use std::sync::Arc;
use v2_runtime_core::SharedSettingsSnapshot;

pub(crate) enum InstallOutcome {
    Rejected,
    Pending,
    Active,
    Disabled,
}

pub(super) struct InstalledPlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) active: Option<ActivePipeline>,
    pub(super) acknowledgements: u8,
    pub(super) gap_mask: u16,
    pub(super) pending_reason: Option<BoundedFailure>,
}

pub(super) struct ActivePipeline {
    pub(super) ingress: ObservationIngress,
    pub(super) audit: OpenInterestAuditIngress,
    pub(super) actor: ManagedActor,
    pub(super) child: ActorMonitor,
    pub(super) completion: Arc<OwnerCompletion>,
    pub(super) epoch: u64,
}

impl ActivePipeline {
    pub(super) fn unavailable(&self) -> bool {
        self.ingress.is_closed()
            || self.completion.failure().has_failure()
            || self.child.has_failure()
            || self.actor.receipt().failure().has_failure()
            || self.actor.receipt().read().is_some()
    }
}

impl Drop for ActivePipeline {
    fn drop(&mut self) {
        self.ingress.close();
        self.actor.request_stop();
        // Normal retirement lets the owner drain every admitted publication
        // lease BEFORE stopping its recorder. Early child stop would unbind a
        // producer paused before capture selection and silently lose that row.
        // Fault/quarantine paths retain the root's explicit child-stop control.
    }
}
