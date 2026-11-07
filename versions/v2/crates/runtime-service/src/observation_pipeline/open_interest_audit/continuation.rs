//! Cold live-collaborator identity check; no queue or telemetry mutation.
use super::{OpenInterestAuditIngress, OpenInterestAuditReceiver};
use std::sync::Arc;

impl OpenInterestAuditIngress {
    /// Absolute accepted clock only for this ingress's actual paired receiver.
    /// Identity and a counter are not producer-fence or queued-work certification.
    pub(in crate::observation_pipeline) fn continuation_accepted(
        &self,
        receiver: &OpenInterestAuditReceiver,
    ) -> Option<u64> {
        Arc::ptr_eq(&self.telemetry, &receiver.telemetry).then(|| receiver.accepted())
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::observation_pipeline::open_interest_audit::CaptureBindingAuthority;
    #[test]
    fn accepts_only_actual_paired_telemetry_including_ingress_clones() {
        let (a, ar) = OpenInterestAuditIngress::bounded(1, CaptureBindingAuthority::default());
        let (b, br) = OpenInterestAuditIngress::bounded(1, CaptureBindingAuthority::default());
        assert_eq!(a.continuation_accepted(&ar), Some(0));
        assert_eq!(a.clone().continuation_accepted(&ar), Some(0));
        assert_eq!(a.continuation_accepted(&br), None);
        assert_eq!(b.continuation_accepted(&ar), None);
    }
    #[test]
    fn paired_clock_read_does_not_poll_or_mutate_fairness_even_at_counter_max() {
        let (a, rx) = OpenInterestAuditIngress::bounded(1, CaptureBindingAuthority::default());
        let before = rx.primary_turn;
        // Counter-seeded control, not a claim of authenticated source history.
        rx.telemetry
            .accepted
            .store(u64::MAX, std::sync::atomic::Ordering::Release);
        assert_eq!(a.continuation_accepted(&rx), Some(u64::MAX));
        assert_eq!(rx.primary_turn, before);
        assert_eq!(rx.pending(), 0);
        assert_eq!(rx.accepted(), u64::MAX);
    }
}
