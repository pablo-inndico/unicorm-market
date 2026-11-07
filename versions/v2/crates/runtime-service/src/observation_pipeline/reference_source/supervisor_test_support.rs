use std::sync::atomic::Ordering;

use super::{
    LaneMailbox, ReferenceFamily, ReferencePlan, ReferencePlanPublishOutcome,
    ReferenceSourceSupervisor, try_publish_mailboxes,
};

impl ReferenceSourceSupervisor {
    pub(crate) fn test_bounds(&self) -> (usize, usize, usize) {
        (
            2,
            2,
            self.funding
                .high_water
                .load(Ordering::Acquire)
                .max(self.basis.high_water.load(Ordering::Acquire)),
        )
    }

    pub(crate) fn test_pending_revisions(&self) -> (Option<u64>, Option<u64>) {
        let funding = self
            .funding
            .latest
            .lock()
            .ok()
            .and_then(|plan| plan.as_ref().map(ReferencePlan::revision));
        let basis = self
            .basis
            .latest
            .lock()
            .ok()
            .and_then(|plan| plan.as_ref().map(ReferencePlan::revision));
        (funding, basis)
    }

    pub(crate) fn test_with_mailbox_locked<T>(
        &self,
        family: ReferenceFamily,
        operation: impl FnOnce() -> T,
    ) -> T {
        let mailbox = match family {
            ReferenceFamily::FundingPolicy => &self.funding,
            ReferenceFamily::ProviderBasis => &self.basis,
        };
        let _guard = mailbox.latest.lock().expect("reference mailbox test lock");
        operation()
    }

    pub(crate) fn test_second_lock_contention(
        seed: ReferencePlan,
        replacement: ReferencePlan,
    ) -> (ReferencePlanPublishOutcome, Option<u64>) {
        let funding = LaneMailbox::new();
        let basis = LaneMailbox::new();
        *funding.latest.lock().expect("funding seed lock") = Some(seed);
        let basis_guard = basis.latest.lock().expect("basis contention lock");
        let outcome = try_publish_mailboxes(&funding, &basis, replacement);
        drop(basis_guard);
        let retained = funding
            .latest
            .lock()
            .expect("funding result lock")
            .as_ref()
            .map(ReferencePlan::revision);
        (outcome, retained)
    }
}
