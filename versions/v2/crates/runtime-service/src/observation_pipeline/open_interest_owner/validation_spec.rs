//! Component integration proofs; no archive restoration or operational strategy.
use super::OpenInterestOwner;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress, ObservationReceiver},
    linked_recorder_supervisor::LinkedRecorderState,
    mapper::{self, ObservationWorkItem},
    open_interest_audit::{
        CaptureBindingAuthority, OpenInterestAuditIngress, OpenInterestAuditReceiver,
    },
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
};
use std::sync::{Arc, RwLock};
use v2_market_dataset::{ObservationRecorderSet, RecorderTestGate};
use v2_market_observation::{ObservationFamily, OpenInterestObservationSnapshot};
use v2_runtime_core::{SessionRuntime, SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
mod fixture;
pub(crate) use fixture::Fixture;
mod states;

mod timeout;
