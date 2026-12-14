use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use v2_market_dataset::DatasetRecorderStatus;

use super::open_interest_audit::{
    CaptureBindingAuthority, OpenInterestAuditIngress, OpenInterestAuditReceiver,
};
use super::open_interest_source::supervisor::OpenInterestHistorySupervisor;

pub(super) struct ObservationOwnerContext {
    pub(super) recording_root: Option<PathBuf>,
    pub(super) base_recorder_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    pub(super) current_open_interest_status: Arc<
        RwLock<
            Option<
                crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
            >,
        >,
    >,
    pub(super) history_supervisor: Arc<OpenInterestHistorySupervisor>,
    pub(super) audit_ingress: OpenInterestAuditIngress,
    pub(super) audit_receiver: OpenInterestAuditReceiver,
    pub(super) capture_authority: CaptureBindingAuthority,
}
