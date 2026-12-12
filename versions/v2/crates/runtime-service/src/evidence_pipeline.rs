use std::{
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{SyncSender, TrySendError, sync_channel},
    },
    thread,
    time::Instant,
};

use v2_market_dataset::{DatasetLossAttribution, DatasetRecorderStatus};
use v2_runtime_core::{
    ContextSnapshot, EvidenceSnapshot, LatencyDistribution, LatencySummary, LatencyWindow,
    MarketEvent, MarketObservationSnapshot, MarketStateSnapshot, QueueSnapshot,
    SharedSettingsSnapshot,
};

#[cfg(not(any(feature = "roadmap-6-analysis", feature = "direction-measure")))]
use crate::evidence_pipeline_worker::run_evidence_worker;

use crate::{
    evidence_loss::{LossSender, loss_channel, loss_from_context_drop, loss_from_market_drop},
    evidence_pipeline_worker::{EvidenceWorkerContext, new_publication},
    evidence_recorder::{dataset_root_from_environment, empty_recorder_status},
};

#[derive(Clone)]
pub(crate) struct EvidencePipeline {
    sender: SyncSender<EvidencePipelineCommand>,
    loss_sender: LossSender,
    latest: Arc<RwLock<EvidenceSnapshot>>,
    depth: Arc<AtomicU64>,
    high_water: Arc<AtomicU64>,
    drops: Arc<AtomicU64>,
    loss_overflows: Arc<AtomicU64>,
    capacity: usize,
    #[cfg(feature = "roadmap-6-analysis")]
    analysis: crate::analysis_provider::NativeReader,
    processing: Arc<Mutex<LatencyWindow>>,
    recorder_status: Arc<RwLock<DatasetRecorderStatus>>,
    #[cfg(feature = "roadmap-5e")]
    capture_link: crate::evidence_pipeline_worker::RecorderCaptureLink,
}

#[derive(Clone)]
pub(crate) struct EvidenceWorkItem {
    pub(crate) event: MarketEvent,
    pub(crate) market: MarketStateSnapshot,
    pub(crate) context: ContextSnapshot,
    pub(crate) settings: SharedSettingsSnapshot,
}

pub(crate) struct EvidenceLossWorkItem {
    pub(crate) attribution: DatasetLossAttribution,
    pub(crate) context: ContextSnapshot,
    pub(crate) settings: SharedSettingsSnapshot,
}

pub(crate) struct QueuedEvidenceWorkItem {
    /// Native identity checked before canonical restamping. Only direction uses this verdict.
    #[cfg(feature = "direction-measure")]
    pub(crate) direction_eligible: bool,
    pub(crate) item: EvidenceWorkItem,
    pub(crate) handed_off_at: Instant,
}

pub(crate) struct QueuedContextWorkItem {
    pub(crate) observation: MarketObservationSnapshot,
    pub(crate) settings: SharedSettingsSnapshot,
    pub(crate) handed_off_at: Instant,
}

pub(crate) struct QueuedLossWorkItem {
    pub(crate) item: EvidenceLossWorkItem,
    pub(crate) handed_off_at: Instant,
    pub(crate) applied: bool,
}

pub(crate) enum EvidencePipelineCommand {
    Market(QueuedEvidenceWorkItem),
    Context(QueuedContextWorkItem),
    DrainLoss,
}

#[derive(Clone, Debug)]
pub(crate) struct EvidencePipelineStatus {
    pub(crate) snapshot: EvidenceSnapshot,
    pub(crate) queue: QueueSnapshot,
    pub(crate) processing: LatencySummary,
    pub(crate) processing_latency: LatencyDistribution,
    pub(crate) recorder: DatasetRecorderStatus,
}

impl EvidencePipelineStatus {
    pub(crate) fn unavailable() -> Self {
        Self {
            snapshot: EvidenceSnapshot::unavailable(),
            queue: QueueSnapshot {
                capacity: 0,
                depth: 0,
                high_water_mark: 0,
                drops: 0,
                coalesced: 0,
                oldest_age_us: 0,
            },
            processing: empty_latency(),
            processing_latency: LatencyDistribution::default(),
            recorder: empty_recorder_status(),
        }
    }
}

impl EvidencePipeline {
    #[cfg(feature = "roadmap-5e")]
    /// Read-only native capture eligibility, independent of diagnostic writes.
    pub(crate) fn capture_link(&self) -> crate::evidence_pipeline_worker::RecorderCaptureLink {
        self.capture_link.clone()
    }

    #[cfg(all(test, feature = "roadmap-5e"))]
    pub(crate) fn recorder_status_handle(&self) -> Arc<RwLock<DatasetRecorderStatus>> {
        Arc::clone(&self.recorder_status)
    }

    pub(crate) fn try_publish(&self, item: EvidenceWorkItem) {
        self.try_publish_attributed(item, true);
    }

    pub(crate) fn try_publish_attributed(
        &self,
        item: EvidenceWorkItem,
        #[cfg_attr(not(feature = "direction-measure"), allow(unused_variables))]
        direction_eligible: bool,
    ) {
        let depth = self.depth.fetch_add(1, Ordering::Relaxed) + 1;
        match self
            .sender
            .try_send(EvidencePipelineCommand::Market(QueuedEvidenceWorkItem {
                #[cfg(feature = "direction-measure")]
                direction_eligible,
                item,
                handed_off_at: Instant::now(),
            })) {
            Ok(()) => {
                self.high_water
                    .fetch_max(depth.min(self.capacity as u64), Ordering::Relaxed);
            }
            Err(TrySendError::Full(command) | TrySendError::Disconnected(command)) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                self.drops.fetch_add(1, Ordering::Relaxed);
                if let EvidencePipelineCommand::Market(queued) = command {
                    self.enqueue_loss(loss_from_market_drop(queued.item));
                }
            }
        }
    }

    pub(crate) fn try_publish_context(
        &self,
        observation: MarketObservationSnapshot,
        settings: SharedSettingsSnapshot,
    ) {
        let depth = self.depth.fetch_add(1, Ordering::Relaxed) + 1;
        match self
            .sender
            .try_send(EvidencePipelineCommand::Context(QueuedContextWorkItem {
                observation,
                settings,
                handed_off_at: Instant::now(),
            })) {
            Ok(()) => {
                self.high_water
                    .fetch_max(depth.min(self.capacity as u64), Ordering::Relaxed);
            }
            Err(TrySendError::Full(command) | TrySendError::Disconnected(command)) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                self.drops.fetch_add(1, Ordering::Relaxed);
                if let EvidencePipelineCommand::Context(queued) = command {
                    self.enqueue_loss(loss_from_context_drop(queued));
                }
            }
        }
    }

    pub(crate) fn try_publish_loss(&self, item: EvidenceLossWorkItem) {
        self.enqueue_loss(QueuedLossWorkItem {
            item,
            handed_off_at: Instant::now(),
            applied: false,
        });
    }

    fn enqueue_loss(&self, item: QueuedLossWorkItem) {
        #[cfg(feature = "roadmap-6-analysis")]
        let _revocation = self.analysis.revoke();
        if self.loss_sender.try_send(item).is_err() {
            self.loss_overflows.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let depth = self.depth.fetch_add(1, Ordering::Relaxed) + 1;
        match self.sender.try_send(EvidencePipelineCommand::DrainLoss) {
            Ok(()) => {
                self.high_water
                    .fetch_max(depth.min(self.capacity as u64), Ordering::Relaxed);
            }
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
    #[cfg(feature = "roadmap-6-analysis")]
    pub(crate) fn analysis_reader(&self) -> crate::analysis_provider::NativeReader {
        self.analysis.clone()
    }

    pub(crate) fn status(&self) -> EvidencePipelineStatus {
        let depth = self.depth.load(Ordering::Relaxed) as usize;
        let (processing, processing_latency) = self.processing.lock().map_or_else(
            |_| (empty_latency(), LatencyDistribution::default()),
            |value| (value.summary(), value.distribution()),
        );
        EvidencePipelineStatus {
            snapshot: self
                .latest
                .read()
                .map_or_else(|_| EvidenceSnapshot::unavailable(), |value| value.clone()),
            queue: QueueSnapshot {
                capacity: self.capacity,
                depth,
                high_water_mark: self.high_water.load(Ordering::Relaxed) as usize,
                drops: self
                    .drops
                    .load(Ordering::Relaxed)
                    .saturating_add(self.loss_overflows.load(Ordering::Relaxed)),
                coalesced: 0,
                oldest_age_us: 0,
            },
            processing,
            processing_latency,
            recorder: self
                .recorder_status
                .read()
                .map_or_else(|_| empty_recorder_status(), |value| value.clone()),
        }
    }
}

fn empty_latency() -> LatencySummary {
    LatencySummary {
        count: 0,
        p50_us: 0,
        p95_us: 0,
        p99_us: 0,
        max_us: 0,
    }
}

#[cfg(test)]
#[path = "evidence_pipeline_spec.rs"]
mod spec;

#[path = "evidence_pipeline/start.rs"]
mod start;
