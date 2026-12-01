//! Explicit collaborators and audit worldline; never part of serialized owner state.
use crate::observation_pipeline::{
    open_interest_audit::{OpenInterestAuditIngress, OpenInterestAuditReceiver},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    shell_state::{ShellStateError, ensure},
};
use std::sync::{Arc, RwLock};

/// Live identity check or a caller-declared recorded absolute replay clock.
/// Replay input does not authenticate a journal or create restored native queues.
pub(in crate::observation_pipeline) enum AuditClock<'a> {
    Live(&'a OpenInterestAuditReceiver),
    ReplayLogical { accepted: u64 },
}
impl<'a> From<&'a OpenInterestAuditReceiver> for AuditClock<'a> {
    /// Select a live receiver; pairing is checked against the installed ingress at rebind.
    fn from(receiver: &'a OpenInterestAuditReceiver) -> Self {
        Self::Live(receiver)
    }
}
impl From<u64> for AuditClock<'_> {
    /// Caller-declared recorded absolute total, not a native counter reset or journal proof.
    fn from(accepted: u64) -> Self {
        Self::ReplayLogical { accepted }
    }
}
pub(in crate::observation_pipeline) struct OpenInterestRebind<'a> {
    pub current_status: Arc<
        RwLock<
            Option<
                crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
            >,
        >,
    >,
    pub history_supervisor: Arc<OpenInterestHistorySupervisor>,
    pub audit: OpenInterestAuditIngress,
    pub clock: AuditClock<'a>,
}
impl OpenInterestRebind<'_> {
    pub(super) fn validate(&self, baseline: u64) -> Result<(), ShellStateError> {
        let absolute = match self.clock {
            AuditClock::Live(receiver) => self
                .audit
                .continuation_accepted(receiver)
                .ok_or(ShellStateError::Invalid("oi.audit.pair"))?,
            AuditClock::ReplayLogical { accepted } => accepted,
        };
        ensure(absolute >= baseline, "oi.audit.absolute_floor")
    }
}
