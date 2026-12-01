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

use crate::{
    evidence_loss::{LossSender, loss_channel, loss_from_context_drop, loss_from_market_drop},
    evidence_pipeline_worker::{EvidenceWorkerContext, new_publication, run_evidence_worker},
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
    pub(crate) fn start(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let (sender, receiver) = sync_channel::<EvidencePipelineCommand>(capacity);
        let (loss_sender, loss_receiver) = loss_channel(capacity.max(64));
        let latest = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
        let depth = Arc::new(AtomicU64::new(0));
        let high_water = Arc::new(AtomicU64::new(0));
        let drops = Arc::new(AtomicU64::new(0));
        let loss_overflows = Arc::new(AtomicU64::new(0));
        let processing = Arc::new(Mutex::new(LatencyWindow::new(2_048)));
        let recorder_status = Arc::new(RwLock::new(empty_recorder_status()));
        let worker_latest = Arc::clone(&latest);
        let worker_depth = Arc::clone(&depth);
        let worker_processing = Arc::clone(&processing);
        let worker_loss_overflows = Arc::clone(&loss_overflows);
        let worker_recorder_status = new_publication(Arc::clone(&recorder_status));
        #[cfg(feature = "roadmap-5e")]
        let capture_link = worker_recorder_status.link();
        let dataset_root = dataset_root_from_environment();
        thread::Builder::new()
            .name("v2-market-evidence".to_owned())
            .spawn(move || {
                run_evidence_worker(EvidenceWorkerContext {
                    receiver,
                    loss_receiver,
                    latest: worker_latest,
                    depth: worker_depth,
                    processing: worker_processing,
                    loss_overflows: worker_loss_overflows,
                    recorder_status: worker_recorder_status,
                    dataset_root,
                });
            })
            .expect("market evidence worker must start");
        Self {
            sender,
            loss_sender,
            latest,
            depth,
            high_water,
            drops,
            loss_overflows,
            capacity,
            processing,
            recorder_status,
            #[cfg(feature = "roadmap-5e")]
            capture_link,
        }
    }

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
        let depth = self.depth.fetch_add(1, Ordering::Relaxed) + 1;
        match self
            .sender
            .try_send(EvidencePipelineCommand::Market(QueuedEvidenceWorkItem {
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
