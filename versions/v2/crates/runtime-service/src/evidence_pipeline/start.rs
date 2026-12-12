//! Existing startup body, mechanically separated from bounded producer handoff.
use super::*;
impl EvidencePipeline {
    #[cfg_attr(feature = "direction-measure", allow(dead_code))]
    pub(crate) fn start(capacity: usize) -> Self {
        Self::start_with(
            capacity,
            #[cfg(feature = "direction-measure")]
            None,
        )
    }

    /// The pipeline with the measurement-only direction owner on its
    /// worker; `None` unless `direction.mode = measure`.
    #[cfg(feature = "direction-measure")]
    pub(crate) fn start_measuring(
        capacity: usize,
        direction: Option<crate::direction_owner::DirectionOwner>,
    ) -> Self {
        Self::start_with(capacity, direction)
    }

    fn start_with(
        capacity: usize,
        #[cfg(feature = "direction-measure")] direction: Option<
            crate::direction_owner::DirectionOwner,
        >,
    ) -> Self {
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
        #[cfg(feature = "roadmap-6-analysis")]
        let analysis = crate::analysis_provider::NativeReader::new(latest.clone());
        #[cfg(feature = "roadmap-6-analysis")]
        let worker_analysis = analysis.clone();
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
                let context = EvidenceWorkerContext {
                    receiver,
                    loss_receiver,
                    latest: worker_latest,
                    depth: worker_depth,
                    processing: worker_processing,
                    loss_overflows: worker_loss_overflows,
                    recorder_status: worker_recorder_status,
                    dataset_root,
                };
                #[cfg(feature = "direction-measure")]
                crate::evidence_pipeline_worker::run(
                    context,
                    #[cfg(feature = "roadmap-6-analysis")]
                    Some(worker_analysis),
                    direction,
                );
                #[cfg(all(feature = "roadmap-6-analysis", not(feature = "direction-measure")))]
                crate::evidence_pipeline_worker::run_evidence_worker_with_analysis(
                    context,
                    worker_analysis,
                );
                #[cfg(not(any(feature = "roadmap-6-analysis", feature = "direction-measure")))]
                run_evidence_worker(context);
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
            #[cfg(feature = "roadmap-6-analysis")]
            analysis,
            processing,
            recorder_status,
            #[cfg(feature = "roadmap-5e")]
            capture_link,
        }
    }
}
