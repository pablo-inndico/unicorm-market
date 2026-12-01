//! F2-only preserving admission. Existing lossy producer semantics are unchanged.
use super::{IngressOutcome, ObservationIngress, binding::capture_binding};
use crate::observation_pipeline::{
    mapper::ObservationWorkItem, open_interest_audit::CaptureBinding,
};
use std::sync::{Arc, mpsc::TrySendError};
use v2_market_observation::ObservationFamily;
impl ObservationIngress {
    /// F2 identity/accounting exhaustion cannot invalidate another family.
    pub(crate) fn invalidate_top_account(&self) {
        self.partitions[usize::from(ObservationFamily::TopTraderAccountRatio.code() - 1)]
            .telemetry
            .poisoned
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn same_top_account_target(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.partitions, &other.partitions)
    }
    /// Full is a retry, not a discarded observation or a loss boundary.
    #[allow(
        clippy::result_large_err,
        reason = "Return the one owned pending item without allocating on retries."
    )]
    pub(crate) fn try_publish_top_account(
        &self,
        mut item: ObservationWorkItem,
    ) -> Result<(), (IngressOutcome, ObservationWorkItem)> {
        let family = item.observation.header.family;
        if family != ObservationFamily::TopTraderAccountRatio
            || !Arc::ptr_eq(&item.settings, &self.settings)
            || !super::buffered_family(family, &self.settings)
        {
            return Err((IngressOutcome::Unavailable, item));
        }
        let Some(_lease) = self.gate.try_enter() else {
            return Err((IngressOutcome::Unavailable, item));
        };
        let partition = &self.partitions[usize::from(family.code() - 1)];
        let generation = item.observation.header.sample.source.source_generation;
        if generation
            < partition
                .telemetry
                .generation
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err((IngressOutcome::Unavailable, item));
        }
        item.capture_binding = capture_binding(
            &self.settings,
            self.base_status.as_ref(),
            &self.capture_authority,
        );
        let reserved = partition.telemetry.reserve();
        match partition.sender.try_send(item) {
            Ok(()) => {
                // Only actual acceptance can replace generation/loss authority.
                // F2 has one source-lane writer; an unexpected competing older
                // commit is already queued, so acknowledge it and fail F2 closed.
                if !partition.telemetry.admit_generation(generation) {
                    self.invalidate_top_account();
                }
                partition.telemetry.accepted(reserved);
                Ok(())
            }
            Err(error) => {
                partition.telemetry.rejected();
                let (outcome, mut item) = match error {
                    TrySendError::Full(item) => (IngressOutcome::Full, item),
                    TrySendError::Disconnected(item) => (IngressOutcome::Disconnected, item),
                };
                // Capture identity belongs to successful admission, not a retry.
                item.capture_binding = CaptureBinding::unbound();
                Err((outcome, item))
            }
        }
    }
}
