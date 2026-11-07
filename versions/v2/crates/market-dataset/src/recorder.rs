use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};

use v2_runtime_core::{DatasetPolicy, LatencyDistribution, QueueSnapshot, SharedSettingsSnapshot};

use crate::{
    DatasetRecord,
    recorder_completion::allocate_capture_run,
    recorder_status::{DatasetRecorderStatus, WorkerStatus},
    recorder_storage::{acquire_writer_lease, enforce_run_retention, recover_abandoned_runs},
    recorder_worker::{RecorderWorkerContext, run_recorder_worker},
};

pub(crate) enum RecorderCommand {
    Record(Box<DatasetRecord>, Instant),
    Loss(Box<DatasetRecord>, Instant),
    ExactLoss(Box<DatasetRecord>, Instant),
    Flush(SyncSender<Result<(), String>>),
    Rotate {
        policy: DatasetPolicy,
        revision: u64,
        fingerprint: u64,
        instrument: String,
        reply: SyncSender<Result<(), String>>,
    },
}
pub struct AsyncDatasetRecorder {
    settings: Arc<RwLock<SharedSettingsSnapshot>>,
    pub(crate) sender: Option<SyncSender<RecorderCommand>>,
    pub(crate) worker: Option<JoinHandle<()>>,
    pub(crate) depth: Arc<AtomicU64>,
    pub(crate) high_water: Arc<AtomicU64>,
    pub(crate) drops: Arc<AtomicU64>,
    status: Arc<Mutex<WorkerStatus>>,
    pub(crate) loss_overflows: Arc<AtomicU64>,
    pub(crate) capacity: Arc<AtomicU64>,
    physical_capacity: usize,
    capture_run_id: String,
}

impl AsyncDatasetRecorder {
    pub fn start(settings: SharedSettingsSnapshot, root: PathBuf) -> Result<Self, String> {
        Self::start_internal(
            settings,
            root,
            #[cfg(test)]
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn start_with_test_stack(
        settings: SharedSettingsSnapshot,
        root: PathBuf,
        stack_size: usize,
    ) -> Result<Self, String> {
        Self::start_internal(settings, root, Some(stack_size))
    }

    fn start_internal(
        settings: SharedSettingsSnapshot,
        root: PathBuf,
        #[cfg(test)] stack_size: Option<usize>,
    ) -> Result<Self, String> {
        let policy = settings.candidate().dataset_policy.clone();
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let writer_lease = acquire_writer_lease(&root)?;
        let setup =
            recover_abandoned_runs(&root).and_then(|_| allocate_capture_run(&root, &settings));
        let (capture_run_id, run_root) = setup?;
        enforce_run_retention(&root, policy.retention_segments);
        let physical_capacity = policy.queue_capacity.saturating_mul(2).clamp(1_024, 65_536);
        let (sender, receiver) = mpsc::sync_channel(physical_capacity);
        let depth = Arc::new(AtomicU64::new(0));
        let high_water = Arc::new(AtomicU64::new(0));
        let drops = Arc::new(AtomicU64::new(0));
        let status = Arc::new(Mutex::new(WorkerStatus::new()));
        let loss_overflows = Arc::new(AtomicU64::new(0));
        let capacity = Arc::new(AtomicU64::new(policy.queue_capacity as u64));
        let worker_depth = Arc::clone(&depth);
        let worker_status = Arc::clone(&status);
        let worker_drops = Arc::clone(&drops);
        let worker_run_id = capture_run_id.clone();
        let worker_loss_overflows = Arc::clone(&loss_overflows);
        let settings_revision = settings.revision();
        let settings_fingerprint = settings.fingerprint();
        let instrument = settings.pair().as_str().to_owned();
        let builder = thread::Builder::new().name("v2-market-dataset".to_owned());
        #[cfg(test)]
        let builder = match stack_size {
            Some(size) => builder.stack_size(size),
            None => builder,
        };
        let worker = builder.spawn(move || {
            run_recorder_worker(RecorderWorkerContext {
                receiver,
                depth: worker_depth,
                status: worker_status,
                drops: worker_drops,
                loss_overflows: worker_loss_overflows,
                run_root,
                capture_run_id: worker_run_id,
                writer_lease,
                policy,
                settings_revision,
                settings_fingerprint,
                instrument,
            });
        });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                return Err(format!("cannot start dataset recorder: {error}"));
            }
        };
        Ok(Self {
            settings: Arc::new(RwLock::new(settings)),
            sender: Some(sender),
            worker: Some(worker),
            depth,
            high_water,
            drops,
            status,
            loss_overflows,
            capacity,
            physical_capacity,
            capture_run_id,
        })
    }

    #[must_use]
    pub fn settings_snapshot(&self) -> Option<SharedSettingsSnapshot> {
        self.settings
            .read()
            .ok()
            .map(|settings| Arc::clone(&settings))
    }

    pub fn rotate_settings(&self, settings: SharedSettingsSnapshot) -> Result<(), String> {
        let policy = settings.candidate().dataset_policy.clone();
        if policy.queue_capacity > self.physical_capacity {
            return Err(format!(
                "dataset queue capacity {} exceeds active physical bound {}",
                policy.queue_capacity, self.physical_capacity
            ));
        }
        let sender = self
            .sender
            .as_ref()
            .ok_or_else(|| "recorder is closed".to_owned())?;
        let (reply, receiver) = mpsc::sync_channel(1);
        let reserved_depth = self.reserve_depth();
        sender
            .send(RecorderCommand::Rotate {
                policy: policy.clone(),
                revision: settings.revision(),
                fingerprint: settings.fingerprint(),
                instrument: settings.pair().as_str().to_owned(),
                reply,
            })
            .map_err(|_| {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                "recorder disconnected".to_owned()
            })?;
        self.observe_high_water(reserved_depth);
        receiver
            .recv()
            .map_err(|_| "recorder rotation disconnected".to_owned())??;
        self.capacity
            .store(policy.queue_capacity as u64, Ordering::Relaxed);
        if let Ok(mut current) = self.settings.write() {
            *current = settings;
        }
        Ok(())
    }

    pub fn flush(&self) -> Result<(), String> {
        let sender = self
            .sender
            .as_ref()
            .ok_or_else(|| "recorder is closed".to_owned())?;
        let (reply, receiver) = mpsc::sync_channel(1);
        let reserved_depth = self.reserve_depth();
        if sender.send(RecorderCommand::Flush(reply)).is_err() {
            self.depth.fetch_sub(1, Ordering::Relaxed);
            return Err("recorder disconnected".to_owned());
        }
        self.observe_high_water(reserved_depth);
        receiver
            .recv()
            .map_err(|_| "recorder flush disconnected".to_owned())?
    }

    #[must_use]
    pub fn status(&self) -> DatasetRecorderStatus {
        let state = self.status.lock();
        let (
            segments,
            records,
            incomplete,
            lag,
            latency,
            segment_write_latency,
            manifest_write_latency,
            last_segment_bytes,
            error,
            active_segment_id,
            manifest_complete,
        ) = state.map_or(
            (
                0,
                0,
                0,
                0,
                LatencyDistribution::default(),
                LatencyDistribution::default(),
                LatencyDistribution::default(),
                0,
                Some("status unavailable".to_owned()),
                0,
                false,
            ),
            |value| {
                (
                    value.segments,
                    value.records,
                    value.incomplete_segments,
                    value.recorder_lag_us,
                    value.recorder_latency.distribution(),
                    value.segment_write_latency.distribution(),
                    value.manifest_write_latency.distribution(),
                    value.last_segment_bytes,
                    value.last_error.clone(),
                    value.active_segment_id,
                    value.manifest_complete,
                )
            },
        );
        let (source_revision, source_fingerprint) = self
            .settings
            .read()
            .map_or((0, 0), |value| (value.revision(), value.fingerprint()));
        DatasetRecorderStatus {
            queue: QueueSnapshot {
                capacity: self.capacity.load(Ordering::Relaxed) as usize,
                depth: self.depth.load(Ordering::Relaxed) as usize,
                high_water_mark: self.high_water.load(Ordering::Relaxed) as usize,
                drops: self.drops.load(Ordering::Relaxed),
                coalesced: 0,
                oldest_age_us: lag,
            },
            segments,
            records,
            incomplete_segments: incomplete,
            recorder_lag_us: lag,
            recorder_latency: latency,
            segment_write_latency,
            manifest_write_latency,
            last_segment_bytes,
            last_error: error,
            source_revision,
            source_fingerprint,
            capture_run_id: self.capture_run_id.clone(),
            active_segment_id,
            manifest_complete,
        }
    }
}
