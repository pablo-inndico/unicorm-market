//! Owned real writers; unknown construction/closure never permits root removal.
use super::*;
use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord};
use v2_runtime_core::{DatasetPolicy, MarketEvent, TradeEvent};
pub(super) struct Fixture {
    state: Option<OwnerState>,
    history: Option<Arc<OpenInterestHistorySupervisor>>,
    pub(super) recorder: Option<Arc<ObservationRecorderSet>>,
    gate: Option<RecorderTestGate>,
    authority: CaptureBindingAuthority,
    pub(super) root: PathBuf,
    pub(super) id: BaseCaptureRunId,
    base: Option<AsyncDatasetRecorder>,
    owned: bool,
    constructing: bool,
    closed: bool,
}
impl Fixture {
    pub(super) fn new() -> Self {
        let parent = PathBuf::from(
            std::env::var_os("V2_F3_RECORDING_PROOF_ROOT")
                .expect("admitted parent capability required"),
        );
        assert!(parent.is_dir());
        let root = parent.join(format!("child-{}-{}", std::process::id(), crate::now_us()));
        let mut f = Self {
            state: None,
            history: None,
            recorder: None,
            gate: None,
            authority: CaptureBindingAuthority::default(),
            root,
            id: BaseCaptureRunId::new("f3-isolation-startup").unwrap(),
            base: None,
            owned: false,
            constructing: false,
            closed: false,
        };
        fs::create_dir(&f.root).unwrap();
        f.owned = true;
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy = DatasetPolicy {
            enabled: true,
            queue_capacity: 4,
            segment_rows: 1,
            retention_segments: 2,
        };
        c.observation_policy.top_trader_position_ratio_sampler = true;
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.companion_recording_enabled = true;
        c.observation_policy.sampled_queue_capacity = 32;
        c.observation_policy.loss_lineage_capacity = 4;
        let s = SettingsPort::new().apply(c).unwrap();
        f.constructing = true;
        f.base = Some(AsyncDatasetRecorder::start(s.clone(), f.root.join("base")).unwrap());
        f.id = BaseCaptureRunId::new(f.base.as_ref().unwrap().status().capture_run_id).unwrap();
        let a = CaptureBindingAuthority::default();
        let (ingress, receiver) = ObservationIngress::bounded_linked(s.clone(), None, a.clone());
        let (audit, audit_receiver) =
            OpenInterestAuditIngress::bounded_with_gate(4, a.clone(), ingress.publication_gate());
        let history = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
        f.history = Some(history.clone());
        let context = ObservationOwnerContext {
            recording_root: None,
            base_recorder_status: None,
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: history,
            audit_ingress: audit,
            audit_receiver,
            capture_authority: a,
        };
        f.state = Some(OwnerState::new(
            receiver,
            ingress,
            s.clone(),
            ObservationCache::new(),
            Arc::new(AtomicBool::new(true)),
            context,
        ));
        let (r, gate) = ObservationRecorderSet::start_with_blocked_family(
            f.root.join("companion"),
            s,
            f.id.clone(),
            64,
            4,
            F3,
        )
        .unwrap();
        f.gate = Some(gate);
        let r = Arc::new(r);
        f.recorder = Some(r.clone());
        f.constructing = false;
        assert!(f.authority.publish(Some(r.clone())));
        let state = f.state.as_mut().unwrap();
        state.recorder.recorder = Some(r);
        state.recorder.state = LinkedRecorderState::Ready;
        let quality = observation(&state.settings, true);
        f.process(quality, false);
        f
    }
    pub(super) fn state(&mut self) -> &mut OwnerState {
        self.state.as_mut().unwrap()
    }
    pub(super) fn process(&mut self, value: TypedObservation, captured: bool) {
        let s = self.state.as_ref().unwrap().settings.clone();
        let item = mapper::direct_work_item(value, &s).unwrap();
        let bound = captured.then(|| self.authority.bind_exact(self.id.as_str()));
        let r = self.recorder.as_ref().unwrap().clone();
        let id = self.id.clone();
        let state = self.state();
        assert_eq!(state.ingress.try_publish(item), IngressOutcome::Accepted);
        state.current = state.receiver.try_next();
        let item = state.current.as_mut().unwrap();
        assert!(Arc::ptr_eq(&item.settings, &s));
        if let Some(binding) = bound {
            assert_eq!(binding.id(), Some(&id));
            assert!(std::ptr::eq(binding.recorder().unwrap(), r.as_ref()));
            item.capture_binding = binding;
        }
        assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
        assert!(state.current.is_none());
    }
    pub(super) fn base_progress_while_f3_blocked(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while {
            let t = self
                .recorder
                .as_ref()
                .unwrap()
                .status(ObservationFamily::ExecutedTrade);
            t.records != 64 || t.depth != 0
        } {
            assert!(
                Instant::now() < deadline,
                "healthy trade recorder stalled behind F3"
            );
            std::thread::yield_now();
        }
        let base = self.base.as_ref().unwrap();
        let s = &self.state.as_ref().unwrap().settings;
        let now = crate::now_us();
        let trade = MarketEvent::Trade(TradeEvent {
            symbol: s.pair().as_str().into(),
            trade_id: 1,
            price: 100.0,
            quantity: 1.0,
            exchange_time_us: now,
            received_time_us: now,
        });
        base.try_record(DatasetRecord::from_attributed_market_event(&trade, s));
        base.flush().unwrap();
        let status = base.status();
        assert_eq!(status.records, 1);
        assert!(status.segments >= 1 && status.last_error.is_none());
        assert_eq!(status.queue.drops, 0);
        assert_eq!(
            (status.source_revision, status.source_fingerprint),
            (s.revision(), s.fingerprint())
        );
        assert_eq!(
            self.recorder.as_ref().unwrap().status(F3).records,
            0,
            "blocked writer unexpectedly drained"
        );
        drop(self.base.take()); // Actual base join while F3 remains blocked.
        let base_files = files(&self.root.join("base"));
        let manifests = base_files
            .iter()
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with(".manifest.json")
            })
            .map(|p| serde_json::from_slice::<serde_json::Value>(&fs::read(p).unwrap()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(manifests.len(), 1);
        assert_eq!(manifests[0]["row_count"], 1);
        assert_eq!(manifests[0]["complete"], true);
        assert!(
            base_files
                .iter()
                .any(|p| p.extension().is_some_and(|e| e == "parquet"))
        );

        let blocked = self.recorder.as_ref().unwrap().status(F3);
        assert_eq!(
            (blocked.records, blocked.depth, blocked.bytes),
            (0, 32, 512 * 1024)
        );
    }
    pub(super) fn finish(&mut self) {
        if self.closed {
            return;
        }
        if let Some(g) = &self.gate {
            g.release();
        }
        if let Some(state) = self.state.as_mut() {
            state.current = None;
            state.recorder.recorder = None;
        }
        assert!(self.authority.publish(None));
        if let Some(r) = self.recorder.take() {
            let mut r = Arc::try_unwrap(r)
                .ok()
                .expect("exclusive recorder after aliases retire");
            let result = r.close_in_place();
            assert!(r.shutdown_complete(), "error is not a join witness");
            if !std::thread::panicking() {
                assert!(result.is_err());
                assert_eq!(r.status(F3).records, 32);
            }
        }
        if let Some(mut state) = self.state.take() {
            state.ingress.close();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !state.shutdown_step(&mut |_| {}) {
                assert!(Instant::now() < deadline, "owner child shutdown deadline");
                std::thread::yield_now();
            }
            assert_eq!(state.child_result, Some(Ok(())));
            drop(state);
        }
        if let Some(h) = self.history.take() {
            drop(
                Arc::try_unwrap(h)
                    .ok()
                    .expect("exclusive idle history owner"),
            );
        }
        if let Some(b) = self.base.as_ref() {
            b.flush().unwrap();
        }
        drop(self.base.take());
        self.closed = !self.constructing;
    }
    pub(super) fn remove(&mut self) {
        assert!(self.closed, "unknown closure cannot remove root");
        let paths = files(&self.root);
        let bytes: u64 = paths.iter().map(|p| p.metadata().unwrap().len()).sum();
        assert!(bytes <= 2 * 1024 * 1024 && paths.len() <= 64);
        println!("F3_ISOLATION_RESOURCE=bytes={bytes};files={}", paths.len());
        fs::remove_dir_all(&self.root).unwrap();
        assert!(!self.root.try_exists().unwrap());
        self.owned = false;
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let panicking = std::thread::panicking();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.finish();
            if self.owned && self.closed && !panicking {
                self.remove();
            }
        }));
        if let Err(e) = result {
            if panicking {
                eprintln!("F3 isolation cleanup unknown; preserve owned root");
            } else {
                std::panic::resume_unwind(e);
            }
        }
    }
}
pub(super) fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(files(&p));
        } else {
            out.push(p);
        }
    }
    out
}
