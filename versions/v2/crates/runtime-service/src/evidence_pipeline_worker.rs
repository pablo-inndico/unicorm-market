use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc::Receiver,
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord, DatasetRecorderStatus};
use v2_runtime_core::{EvidenceSnapshot, LatencyWindow, MarketEvidenceStage};

use crate::{
    evidence_pipeline::{EvidencePipelineCommand, QueuedLossWorkItem},
    evidence_pipeline_overflow::consume_lineage_overflows,
    evidence_recorder::{ensure_recorder, publish_recorder_error},
};

pub(crate) struct EvidenceWorkerContext {
    pub(crate) receiver: Receiver<EvidencePipelineCommand>,
    pub(crate) loss_receiver: Receiver<QueuedLossWorkItem>,
    pub(crate) latest: Arc<RwLock<EvidenceSnapshot>>,
    pub(crate) depth: Arc<AtomicU64>,
    pub(crate) processing: Arc<Mutex<LatencyWindow>>,
    pub(crate) loss_overflows: Arc<AtomicU64>,
    pub(crate) recorder_status: Arc<RwLock<DatasetRecorderStatus>>,
    pub(crate) dataset_root: PathBuf,
}

pub(crate) fn run_evidence_worker(context: EvidenceWorkerContext) {
    let EvidenceWorkerContext {
        receiver,
        loss_receiver,
        latest,
        depth,
        processing,
        loss_overflows,
        recorder_status,
        dataset_root,
    } = context;
    let mut stage = MarketEvidenceStage::from_settings(None);
    let mut recorder: Option<AsyncDatasetRecorder> = None;
    let mut applied_loss_overflows = 0_u64;
    let mut recorded_loss_overflows = 0_u64;
    let mut pending_command: Option<Box<EvidencePipelineCommand>> = None;
    let mut pending_loss: Option<Box<QueuedLossWorkItem>> = None;
    loop {
        let result = if let Some(command) = pending_command.take() {
            process_command(
                *command,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
            )
            .map_err(|command| pending_command = Some(command))
        } else if let Some(queued) = pending_loss.take() {
            process_loss(
                *queued,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
            )
            .map_err(|queued| pending_loss = Some(queued))
        } else if let Some(queued) = next_loss(&loss_receiver) {
            process_loss(
                queued,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
            )
            .map_err(|queued| pending_loss = Some(queued))
        } else {
            let Ok(command) = receiver.recv() else {
                break;
            };
            depth.fetch_sub(1, Ordering::Relaxed);
            process_command(
                command,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
            )
            .map_err(|command| pending_command = Some(command))
        };
        publish_worker_state(
            result.ok(),
            &stage,
            &recorder,
            &recorder_status,
            &processing,
            &latest,
        );
        if pending_command.is_some() || pending_loss.is_some() {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn prepare(
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    dataset_root: &std::path::Path,
    status: &RwLock<DatasetRecorderStatus>,
) -> bool {
    if let Err(error) = ensure_recorder(stage, recorder, settings, dataset_root) {
        publish_recorder_error(status, error);
        return false;
    }
    true
}

fn next_loss(receiver: &Receiver<QueuedLossWorkItem>) -> Option<QueuedLossWorkItem> {
    receiver.try_recv().ok()
}

#[allow(clippy::too_many_arguments)]
fn process_command(
    command: EvidencePipelineCommand,
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    dataset_root: &std::path::Path,
    recorder_status: &RwLock<DatasetRecorderStatus>,
    loss_overflows: &AtomicU64,
    applied_loss_overflows: &mut u64,
    recorded_loss_overflows: &mut u64,
) -> Result<Instant, Box<EvidencePipelineCommand>> {
    let settings = match &command {
        EvidencePipelineCommand::Market(queued) => Some(&queued.item.settings),
        EvidencePipelineCommand::Context(queued) => Some(&queued.settings),
        EvidencePipelineCommand::DrainLoss => None,
    };
    if settings
        .is_some_and(|settings| !prepare(stage, recorder, settings, dataset_root, recorder_status))
    {
        return Err(Box::new(command));
    }
    Ok(match command {
        EvidencePipelineCommand::Market(queued) => {
            if !consume_lineage_overflows(
                stage,
                recorder.as_ref(),
                &queued.item.settings,
                queued.item.market.last_receive_time_us,
                loss_overflows,
                applied_loss_overflows,
                recorded_loss_overflows,
            ) {
                return Err(Box::new(EvidencePipelineCommand::Market(queued)));
            }
            let item = queued.item;
            if let Some(recorder) = recorder.as_ref() {
                recorder.try_record(DatasetRecord::from_attributed_market_event(
                    &item.event,
                    &item.settings,
                ));
            }
            stage.apply(&item.event, &item.market, &item.context);
            if let Some(recorder) = recorder.as_ref() {
                recorder.try_record(DatasetRecord::from_replayable_evidence(
                    stage.snapshot(),
                    stage.replay_policy(),
                    &item.context,
                ));
            }
            queued.handed_off_at
        }
        EvidencePipelineCommand::Context(queued) => {
            let observed_at = queued.observation.observed_at_us;
            if !consume_lineage_overflows(
                stage,
                recorder.as_ref(),
                &queued.settings,
                observed_at,
                loss_overflows,
                applied_loss_overflows,
                recorded_loss_overflows,
            ) {
                return Err(Box::new(EvidencePipelineCommand::Context(queued)));
            }
            stage.refresh_context(observed_at, &queued.observation.context);
            if let Some(recorder) = recorder.as_ref() {
                recorder.try_record(DatasetRecord::from_context(&queued.observation));
                recorder.try_record(DatasetRecord::from_context_evidence(
                    stage.snapshot(),
                    stage.replay_policy(),
                    &queued.observation.context,
                ));
            }
            queued.handed_off_at
        }
        EvidencePipelineCommand::DrainLoss => Instant::now(),
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn process_loss(
    mut queued: QueuedLossWorkItem,
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    dataset_root: &std::path::Path,
    recorder_status: &RwLock<DatasetRecorderStatus>,
    loss_overflows: &AtomicU64,
    applied_loss_overflows: &mut u64,
    recorded_loss_overflows: &mut u64,
) -> Result<Instant, Box<QueuedLossWorkItem>> {
    let observed_at = queued.item.attribution.observed_at_us;
    let recorder_ready = prepare(
        stage,
        recorder,
        &queued.item.settings,
        dataset_root,
        recorder_status,
    );
    if !queued.applied {
        stage.observe_loss(observed_at, queued.item.attribution.count);
        stage.refresh_context(observed_at, &queued.item.context);
        queued.applied = true;
    }
    if !recorder_ready {
        return Err(Box::new(queued));
    }
    if !consume_lineage_overflows(
        stage,
        recorder.as_ref(),
        &queued.item.settings,
        observed_at,
        loss_overflows,
        applied_loss_overflows,
        recorded_loss_overflows,
    ) {
        return Err(Box::new(queued));
    }
    if let Some(recorder) = recorder.as_ref() {
        if !recorder.try_record_exact_loss(DatasetRecord::loss_marker_attributed(
            &queued.item.attribution,
        )) {
            return Err(Box::new(queued));
        }
        recorder.try_record(DatasetRecord::from_context_evidence(
            stage.snapshot(),
            stage.replay_policy(),
            &queued.item.context,
        ));
    }
    Ok(queued.handed_off_at)
}

fn publish_worker_state(
    started: Option<Instant>,
    stage: &MarketEvidenceStage,
    recorder: &Option<AsyncDatasetRecorder>,
    recorder_status: &RwLock<DatasetRecorderStatus>,
    processing: &Mutex<LatencyWindow>,
    latest: &RwLock<EvidenceSnapshot>,
) {
    publish_status(recorder, recorder_status);
    if let Some(started) = started
        && let Ok(mut values) = processing.lock()
    {
        values.observe(started.elapsed().as_micros() as u64);
    }
    if let Ok(mut published) = latest.write() {
        *published = stage.snapshot().clone();
    }
}

fn publish_status(recorder: &Option<AsyncDatasetRecorder>, status: &RwLock<DatasetRecorderStatus>) {
    if let Some(recorder) = recorder
        && let Ok(mut published) = status.write()
    {
        *published = recorder.status();
    }
}
