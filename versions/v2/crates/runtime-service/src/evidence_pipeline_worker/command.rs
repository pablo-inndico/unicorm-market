use super::*;
#[allow(clippy::too_many_arguments)]
pub(super) fn process_command(
    command: EvidencePipelineCommand,
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    dataset_root: &std::path::Path,
    recorder_status: &Publication,
    loss_overflows: &AtomicU64,
    applied_loss_overflows: &mut u64,
    recorded_loss_overflows: &mut u64,
    #[cfg(feature = "roadmap-6-analysis")] analysis: &mut Option<
        crate::analysis_provider::NativeOwner,
    >,
    #[cfg(feature = "direction-measure")] direction: &mut Option<
        crate::direction_owner::DirectionOwner,
    >,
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
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.observe_event(&item.settings, &item.event, &item.market, stage.snapshot());
            }
            #[cfg(feature = "direction-measure")]
            if let Some(owner) = direction.as_mut()
                && owner.bind_scope(&item.settings, &item.market.symbol)
            {
                if queued.direction_eligible {
                    owner.queue_event(
                        item.event,
                        item.market,
                        stage.snapshot(),
                        queued.handed_off_at,
                    );
                } else {
                    owner.reject_foreign();
                }
            }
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
            #[cfg(feature = "direction-measure")]
            if let Some(owner) = direction.as_mut() {
                owner.checkpoint(&queued.settings, observed_at);
            }
            #[cfg(feature = "roadmap-6-analysis")]
            if let Some(owner) = analysis.as_mut() {
                owner.observe_context(
                    &queued.settings,
                    &queued.observation.context,
                    &queued.observation.market,
                    observed_at,
                );
            }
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
