use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::{ObservationPipeline, completion::OwnerCompletion};
use std::{
    fs::{self, File},
    io::Read,
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId,
    continuation::{CandidateScope, inspect_candidate_framing},
};
use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingFence};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Fixture {
    pub pipeline: ObservationPipeline,
    pub settings: SharedSettingsSnapshot,
    pub root: PathBuf,
    pub capture: BaseCaptureRunId,
    base: Option<AsyncDatasetRecorder>,
    completion: Option<Arc<OwnerCompletion>>,
    base_status: CaptureFixture,
    port: SettingsPort,
}

impl Fixture {
    pub fn start(label: &str) -> Self {
        Self::start_profile(label, 4, true)
    }
    pub fn start_deferred(label: &str) -> Self {
        Self::start_profile(label, 8192, false)
    }
    fn start_profile(label: &str, capacity: usize, ready: bool) -> Self {
        let root = std::env::temp_dir().join(format!(
            "v2-custodied-export-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.companion_recording_enabled = true;
        candidate.observation_policy.high_rate_queue_capacity = capacity;
        candidate.dataset_policy.segment_rows = 16;
        candidate.dataset_policy.retention_segments = 2;
        let settings = port.apply(candidate).unwrap();
        let base = AsyncDatasetRecorder::start(settings.clone(), root.join("base")).unwrap();
        let mut status = base.status();
        let capture = BaseCaptureRunId::new(status.capture_run_id.clone()).unwrap();
        if !ready {
            status.capture_run_id.clear();
        }
        let base_status = CaptureFixture::new(&settings, Arc::new(RwLock::new(status)));
        let mut pipeline = ObservationPipeline::with_recording_root_and_status(
            root.join("companion"),
            base_status.link(),
        );
        assert!(pipeline.enable_publication_probe_for_test(settings.clone()));
        if !ready {
            pipeline
                .cache
                .probe_for_test()
                .unwrap()
                .enable_parent_oracle();
        }
        // Ownership is retained before fallible activation or proof assertions.
        let mut retained = Self {
            pipeline,
            settings,
            root,
            capture,
            base: Some(base),
            completion: None,
            base_status,
            port,
        };
        let started =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| retained.activate()));
        if let Err(payload) = started {
            let cleaned = retained.finish();
            assert!(
                cleaned,
                "fixture startup failed and actual cleanup was not confirmed"
            );
            std::panic::resume_unwind(payload);
        }
        retained
    }
    fn activate(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let _ = self.pipeline.apply_settings(self.settings.clone());
            if let Ok(current) = self.pipeline.active.try_read() {
                if let Some(active) = current.as_ref().and_then(|plan| plan.active.as_ref()) {
                    self.completion = Some(active.completion.clone());
                }
            }
            if self.pipeline.ordinary_ready_for_test(&self.settings) {
                break;
            }
            assert!(
                self.completion.is_none(),
                "known failed activation cannot be replaced by an untracked attempt"
            );
            assert!(
                Instant::now() < deadline,
                "actual ordinary owner did not activate"
            );
            std::thread::yield_now();
        }
    }
    pub fn activate_base(&self) {
        self.base_status
            .replace(&self.settings, self.base.as_ref().unwrap().status());
    }

    /// Request real parent shutdown without joining its outstanding File write.
    pub fn request_stop(&self) -> Result<(), String> {
        let disabled = self
            .port
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .map_err(|e| format!("disabled complete Settings rejected: {e:?}"))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if self.pipeline.apply_settings(disabled.clone()) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("disabled complete Settings installation deadline".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn inspect_empty(&self, path: &std::path::Path) -> Result<(), String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut prefix = [0; 70];
        file.read_exact(&mut prefix).map_err(|e| e.to_string())?;
        let count = u16::from_le_bytes(prefix[68..70].try_into().unwrap()) as usize;
        if count != self.capture.as_str().len() || count > 128 {
            return Err("wrong actual capture identity".into());
        }
        let mut id = [0; 128];
        file.read_exact(&mut id[..count])
            .map_err(|e| e.to_string())?;
        if &id[..count] != self.capture.as_str().as_bytes() {
            return Err("candidate relabelled its capture".into());
        }
        let value = |at| u64::from_le_bytes(prefix[at..at + 8].try_into().unwrap());
        let instance =
            ContinuationInstanceId::new(value(16), value(24)).map_err(|e| format!("{e:?}"))?;
        let scope = CandidateScope {
            capture: self.capture.clone(),
            fence: ProcessingFence::new(instance, value(32)),
            admitted_at_us: value(40),
            expected_rpi_rows: 0,
        };
        if scope.fence.ordinal() == 0
            || scope.admitted_at_us == 0
            || scope.admitted_at_us > crate::now_us()
        {
            return Err("invalid actual fence/cut".into());
        }
        let summary = inspect_candidate_framing(path, self.settings.clone(), &scope)?;
        if summary.frame_count != 4 || summary.rpi_rows != 0 {
            return Err("candidate omitted complete roles or fabricated rows".into());
        }
        assert!(Arc::ptr_eq(&summary.settings, &self.settings));
        // Fence is read from framing here, NOT independent parent-fence or
        // cursor authority. The service/control proofs establish those separately.
        Ok(())
    }

    pub fn wait_empty_candidate(&self) -> Result<PathBuf, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut last = "no candidate file".to_owned();
        loop {
            if let Ok(entries) = fs::read_dir(self.root.join("companion")) {
                for entry in entries.take(65).flatten() {
                    let path = entry.path().join("state.candidate");
                    if path.is_file() {
                        match self.inspect_empty(&path) {
                            Ok(()) => return Ok(path),
                            Err(error) => last = error,
                        }
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "actual existing child produced no complete candidate: {last}; artifacts={}",
                    self.root.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn wait_complete_status(&self) -> Result<super::Status, String> {
        let probe = self
            .pipeline
            .cache
            .probe_for_test()
            .expect("instance probe");
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(route) = probe.export_route_for_test() {
                if let Some(status) = route.status() {
                    match status.phase {
                        super::Phase::Complete => return Ok(status),
                        super::Phase::Failed | super::Phase::Quarantined => {
                            return Err(format!("actual export failed: {:?}", status.failure));
                        }
                        _ => {}
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err("actual child did not publish a complete candidate status".into());
            }
            std::thread::yield_now();
        }
    }

    pub fn finish(&mut self) -> bool {
        let disabled = self
            .port
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.completion.as_ref().is_some_and(|c| c.finished()) && Instant::now() < deadline {
            let _ = self.pipeline.apply_settings(disabled.clone());
            std::thread::yield_now();
        }
        let completed = self.completion.as_ref().is_some_and(|c| c.finished());
        self.base_status.close();
        drop(self.base.take()); // Base recorder Drop performs its actual native join.
        // Retain the owned artifact scope; never recursively delete unknown entries.
        completed
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.base.is_some() {
            let _ = self.finish();
        }
    }
}
