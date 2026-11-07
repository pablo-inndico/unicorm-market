//! Actual owned recorder and native cleanup for the isolated F1 proof.
use super::*;
pub(super) struct Fixture {
    state: Option<OwnerState>,
    history: Option<Arc<OpenInterestHistorySupervisor>>,
    pub(super) recorder: Option<Arc<ObservationRecorderSet>>,
    gate: Option<RecorderTestGate>,
    authority: CaptureBindingAuthority,
    pub(super) root: PathBuf,
    owned: bool,
    closed: bool,
    pub(super) id: BaseCaptureRunId,
}
impl Fixture {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "v2-f1-isolation-{}-{}",
            std::process::id(),
            crate::now_us()
        ));
        let mut f = Self {
            state: None,
            history: None,
            recorder: None,
            gate: None,
            authority: CaptureBindingAuthority::default(),
            root,
            owned: false,
            closed: false,
            id: BaseCaptureRunId::new("f1-isolation").unwrap(),
        };
        fs::create_dir(&f.root).unwrap();
        f.owned = true;
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.global_account_ratio_sampler = true;
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.companion_recording_enabled = true;
        c.observation_policy.sampled_queue_capacity = 1;
        let s = SettingsPort::new().apply(c).unwrap();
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
            f.root.clone(),
            s,
            f.id.clone(),
            4,
            4,
            F1,
        )
        .unwrap();
        f.gate = Some(gate);
        let r = Arc::new(r);
        f.recorder = Some(r.clone());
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
                .expect("exclusive actual recorder after aliases retire");
            let result = r.close_in_place();
            assert!(
                r.shutdown_complete(),
                "recording error alone is not a join witness"
            );
            if !std::thread::panicking() {
                assert!(
                    result.is_err(),
                    "two refusals must prevent complete capture"
                );
                assert_eq!((r.status(F1).records, r.status(F1).segments), (1, 2));
            }
        }
        if let Some(mut state) = self.state.take() {
            state.ingress.close();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !state.shutdown_step(&mut |_| {}) {
                assert!(Instant::now() < deadline, "actual child shutdown deadline");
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
        self.closed = true;
    }
    pub(super) fn remove(&mut self) {
        let files = files(&self.root);
        let bytes: u64 = files.iter().map(|p| p.metadata().unwrap().len()).sum();
        assert!(bytes <= 2 * 1024 * 1024 && files.len() <= 64);
        fs::remove_dir_all(&self.root).unwrap();
        assert!(!self.root.try_exists().unwrap());
        self.owned = false;
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.finish();
            if self.owned {
                self.remove();
            }
        }));
        if let Err(e) = result {
            if std::thread::panicking() {
                eprintln!("F1 recorder fixture cleanup unproven");
            } else {
                std::panic::resume_unwind(e);
            }
        }
    }
}
pub(super) fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}
