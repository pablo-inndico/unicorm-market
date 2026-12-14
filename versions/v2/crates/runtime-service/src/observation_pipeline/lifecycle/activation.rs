use super::{InstalledPlan, ObservationPipeline, pending};
use crate::observation_pipeline::{
    ActivePipeline,
    cleanup::CleanupRoot,
    completion::OwnerCompletion,
    ingress::ObservationIngress,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    owner::{ObservationOwner, OwnerInputs},
    owner_context::ObservationOwnerContext,
};
use std::sync::atomic::Ordering;

impl ObservationPipeline {
    /// Caller holds the exclusive latest-plan guard, and the runtime integration
    /// additionally retains its current-Settings guard through this activation.
    pub(super) fn activate(&self, plan: &mut InstalledPlan) {
        let Some(permit) = self.payload_gate.try_acquire() else {
            pending(plan, "prior payload recovery or source destruction pending");
            return;
        };
        let root = match CleanupRoot::global() {
            Ok(root) => root,
            Err(_) => {
                permit.release();
                pending(plan, "cleanup root unavailable");
                return;
            }
        };
        let Some((parent, child)) = root.reserve_pair() else {
            permit.release();
            pending(plan, "cleanup role capacity unavailable");
            return;
        };
        let epoch =
            match self
                .activation_epoch
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |epoch| {
                    epoch.checked_add(1)
                }) {
                Ok(previous) => previous + 1,
                Err(_) => {
                    parent.cancel(Ok(()));
                    child.cancel(Ok(()));
                    permit.release();
                    pending(plan, "activation epoch exhausted");
                    return;
                }
            };
        let authority = CaptureBindingAuthority::default();
        if plan.gap_mask != 0 {
            // No reconstructable suffix is claimed until task 6.8 proves it.
            authority.fail_owner(plan.gap_mask);
        }
        let (ingress, receiver) = ObservationIngress::bounded_linked(
            plan.settings.clone(),
            self.base_capture_link.clone(),
            authority.clone(),
        );
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
            plan.settings
                .candidate()
                .observation_policy
                .loss_lineage_capacity,
            authority.clone(),
            ingress.publication_gate(),
        );
        let probes = [ingress.release_probe(), audit.release_probe()];
        let (completion, publisher) =
            OwnerCompletion::pair(plan.settings.clone(), self.ledger.clone());
        let child_monitor = child.monitor();
        let inputs = OwnerInputs {
            top_position_access: self.top_position_supervisor.access.clone(),
            top_account_access: self.top_account_supervisor.access.clone(),
            receiver,
            ingress: ingress.clone(),
            settings: plan.settings.clone(),
            cache: self.cache.begin_activation(epoch),
            completion: completion.clone(),
            context: ObservationOwnerContext {
                recording_root: plan
                    .settings
                    .candidate()
                    .observation_policy
                    .companion_recording_enabled
                    .then(|| self.recording_root.clone()),
                base_recorder_status: self.base_recorder_status.clone(),
                current_open_interest_status: self.current_open_interest_status.clone(),
                history_supervisor: self.open_interest_history_supervisor.clone(),
                audit_ingress: audit.clone(),
                audit_receiver,
                capture_authority: authority,
            },
        };
        match ObservationOwner::start_reserved(inputs, parent, child, permit, probes, publisher) {
            Ok(actor) => {
                // No source obtains these targets before the real protected
                // parent spawn succeeded. Phase change resets every source ACK.
                plan.active = Some(ActivePipeline {
                    ingress,
                    audit,
                    actor,
                    child: child_monitor,
                    completion,
                    epoch,
                });
                plan.acknowledgements = 0;
                plan.pending_reason = None;
            }
            Err(reason) => {
                plan.pending_reason = Some(reason);
                plan.gap_mask |= super::enabled_mask(&plan.settings);
                // Allocated buffers and the cancelled child are rooted by the
                // NotSpawned parent job until BOTH actual fences are satisfied.
            }
        }
    }
}
