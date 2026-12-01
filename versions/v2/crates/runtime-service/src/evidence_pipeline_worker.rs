use std::{
    sync::{
        Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord};
use v2_runtime_core::{EvidenceSnapshot, LatencyWindow, MarketEvidenceStage};

use crate::{
    evidence_pipeline::{EvidencePipelineCommand, QueuedLossWorkItem},
    evidence_pipeline_overflow::consume_lineage_overflows,
};

#[path = "evidence_idle_receive.rs"]
mod idle_receive;

#[path = "evidence_worker_context.rs"]
mod context;
pub(crate) use context::{EvidenceWorkerContext, Publication, new_publication};
#[path = "evidence_recorder_prepare.rs"]
mod preparation;
use preparation::prepare;
#[cfg(feature = "roadmap-5e")]
pub(crate) use status_publication::capture_control::{CaptureControlError, RecorderCaptureLink};

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "recorder_publication/fixture.rs"]
pub(crate) mod capture_fixture;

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
    #[cfg(feature = "roadmap-5e")]
    let mut recorder = recorder_status.own(None);
    #[cfg(not(feature = "roadmap-5e"))]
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
            let Ok(command) =
                idle_receive::receive(&receiver, || publish_status(&recorder, &recorder_status))
            else {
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

fn next_loss(receiver: &crate::evidence_loss::LossReceiver) -> Option<QueuedLossWorkItem> {
    receiver.try_recv().ok()
}

#[allow(clippy::too_many_arguments)]
fn process_command(
    command: EvidencePipelineCommand,
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    dataset_root: &std::path::Path,
    recorder_status: &Publication,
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
    recorder_status: &Publication,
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
    recorder_status: &Publication,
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

#[path = "evidence_status_publication.rs"]
mod status_publication;
use status_publication::publish_status;

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "evidence_native_control_spec.rs"]
mod native_control_spec;
