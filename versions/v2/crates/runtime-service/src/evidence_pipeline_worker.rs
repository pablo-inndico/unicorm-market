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

#[cfg_attr(feature = "roadmap-6-analysis", allow(dead_code))]
#[cfg_attr(feature = "direction-measure", allow(dead_code))]
pub(crate) fn run_evidence_worker(context: EvidenceWorkerContext) {
    run(
        context,
        #[cfg(feature = "roadmap-6-analysis")]
        None,
        #[cfg(feature = "direction-measure")]
        None,
    );
}
#[cfg(feature = "roadmap-6-analysis")]
#[cfg_attr(feature = "direction-measure", allow(dead_code))]
pub(crate) fn run_evidence_worker_with_analysis(
    context: EvidenceWorkerContext,
    reader: crate::analysis_provider::NativeReader,
) {
    run(
        context,
        Some(reader),
        #[cfg(feature = "direction-measure")]
        None,
    );
}
/// The worker loop. `direction` is the measurement-only direction owner at
/// the post-accept seam, `None` unless `direction.mode = measure`.
pub(crate) fn run(
    context: EvidenceWorkerContext,
    #[cfg(feature = "roadmap-6-analysis")] reader: Option<crate::analysis_provider::NativeReader>,
    #[cfg(feature = "direction-measure")] mut direction: Option<
        crate::direction_owner::DirectionOwner,
    >,
) {
    #[cfg(feature = "roadmap-6-analysis")]
    let mut analysis = reader.map(crate::analysis_provider::NativeOwner::new);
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
    let mut stage = MarketEvidenceStage::with_resources(None, crate::evidence_resources::get());
    #[cfg(feature = "roadmap-5e")]
    let mut recorder = recorder_status.own(None);
    #[cfg(not(feature = "roadmap-5e"))]
    let mut recorder: Option<AsyncDatasetRecorder> = None;
    let mut applied_loss_overflows = 0_u64;
    let mut recorded_loss_overflows = 0_u64;
    let mut pending_command: Option<Box<EvidencePipelineCommand>> = None;
    let mut pending_loss: Option<Box<QueuedLossWorkItem>> = None;
    loop {
        #[cfg(feature = "roadmap-6-analysis")]
        if let Some(owner) = analysis.as_mut() {
            owner.prepare_loss_scan();
        }
        let result = if let Some(command) = pending_command.take() {
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.begin();
            }
            process_command(
                *command,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
                #[cfg(feature = "roadmap-6-analysis")]
                &mut analysis,
                #[cfg(feature = "direction-measure")]
                &mut direction,
            )
            .map_err(|command| pending_command = Some(command))
        } else if let Some(queued) = pending_loss.take() {
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.begin();
            }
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
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.begin();
            }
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
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.losses_drained();
            }
            #[cfg(feature = "direction-measure")]
            let command = idle_receive::receive_measuring(&receiver, &mut direction, || {
                publish_status(&recorder, &recorder_status)
            });
            #[cfg(not(feature = "direction-measure"))]
            let command =
                idle_receive::receive(&receiver, || publish_status(&recorder, &recorder_status));
            let Ok(command) = command else {
                #[cfg(feature = "direction-measure")]
                if let Some(owner) = direction.as_mut() {
                    owner.flush_order();
                }
                break;
            };
            depth.fetch_sub(1, Ordering::Relaxed);
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.begin();
            }
            process_command(
                command,
                &mut stage,
                &mut recorder,
                &dataset_root,
                &recorder_status,
                &loss_overflows,
                &mut applied_loss_overflows,
                &mut recorded_loss_overflows,
                #[cfg(feature = "roadmap-6-analysis")]
                &mut analysis,
                #[cfg(feature = "direction-measure")]
                &mut direction,
            )
            .map_err(|command| pending_command = Some(command))
        };
        let complete = result.is_ok();
        publish_worker_state(
            result.ok(),
            &stage,
            &recorder,
            &recorder_status,
            &processing,
            &latest,
        );
        #[cfg(feature = "roadmap-6-analysis")]
        if let Some(owner) = analysis.as_mut() {
            owner.finish_publication(
                &stage,
                crate::now_us(),
                complete,
                applied_loss_overflows,
                loss_overflows.load(Ordering::Acquire),
            );
        }
        #[cfg(not(feature = "roadmap-6-analysis"))]
        let _ = complete;
        if pending_command.is_some() || pending_loss.is_some() {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn next_loss(receiver: &crate::evidence_loss::LossReceiver) -> Option<QueuedLossWorkItem> {
    receiver.try_recv().ok()
}

#[path = "evidence_pipeline_worker/command.rs"]
mod command;
use command::process_command;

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
