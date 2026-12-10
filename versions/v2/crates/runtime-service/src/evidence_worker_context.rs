//! Worker-owned publication; feature-OFF retains the original metadata Arc.
use crate::{evidence_loss::LossReceiver, evidence_pipeline::EvidencePipelineCommand};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, atomic::AtomicU64, mpsc::Receiver},
};
use v2_market_dataset::DatasetRecorderStatus;
use v2_runtime_core::{EvidenceSnapshot, LatencyWindow};

#[cfg(feature = "roadmap-5e")]
pub(crate) type Publication = super::status_publication::capture_control::RecorderPublication;
#[cfg(not(feature = "roadmap-5e"))]
pub(crate) type Publication = Arc<RwLock<DatasetRecorderStatus>>;

pub(crate) fn new_publication(metadata: Arc<RwLock<DatasetRecorderStatus>>) -> Publication {
    #[cfg(feature = "roadmap-5e")]
    {
        Publication::new(metadata)
    }
    #[cfg(not(feature = "roadmap-5e"))]
    {
        metadata
    }
}

pub(crate) struct EvidenceWorkerContext {
    pub(crate) receiver: Receiver<EvidencePipelineCommand>,
    pub(crate) loss_receiver: LossReceiver,
    pub(crate) latest: Arc<RwLock<EvidenceSnapshot>>,
    pub(crate) depth: Arc<AtomicU64>,
    pub(crate) processing: Arc<Mutex<LatencyWindow>>,
    pub(crate) loss_overflows: Arc<AtomicU64>,
    pub(crate) recorder_status: Publication,
    pub(crate) dataset_root: PathBuf,
}
