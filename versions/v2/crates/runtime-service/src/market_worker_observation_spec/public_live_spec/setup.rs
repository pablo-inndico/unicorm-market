#![cfg(test)]
use super::*;

pub(super) struct Probe {
    pub(super) root: PathBuf,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) state: Arc<Mutex<RuntimeState>>,
    pub(super) worker: MarketWorker,
    pub(super) observation: ObservationPipeline,
    pub(super) evidence: EvidencePipeline,
    pub(super) projection: OperatorProjection,
    pub(super) published: RwLock<v2_runtime_core::OperatorSnapshot>,
}

impl Probe {
    pub(super) fn start() -> Self {
        let root = PathBuf::from(std::env::var_os("V2_PUBLIC_PROOF_ROOT").expect("owned root"));
        assert!(root.is_absolute() && root.is_dir() && !root.is_symlink());
        for (key, path) in [
            ("V2_DATASET_PATH", root.join("base")),
            ("V2_OBSERVATION_DATASET_ROOT", root.join("companion")),
        ] {
            assert_eq!(PathBuf::from(std::env::var_os(key).expect(key)), path);
            assert!(!path.exists(), "fresh recording-OFF namespace required");
        }
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.book_depth = BookDepth::L20;
        candidate.dataset_policy.enabled = false;
        let p = &mut candidate.observation_policy;
        p.executed_trade_bridge = true;
        p.rpi_depth_source = true;
        p.reference_price_bridge = true;
        p.forced_liquidation_bridge = true;
        p.current_open_interest_bridge = true;
        p.historical_open_interest_sampler = true;
        p.global_account_ratio_sampler = true;
        p.funding_policy_sampler_enabled = true;
        p.provider_basis_sampler_enabled = true;
        p.operator_appendix_enabled = true;
        assert!(!p.companion_recording_enabled);
        assert!(!p.top_trader_account_ratio_sampler && !p.top_trader_position_ratio_sampler);
        let settings = port
            .apply(candidate.clone())
            .expect("valid nominal live Settings");
        println!(
            "PUBLIC_SETTINGS revision={} fingerprint={} candidate={candidate:?}",
            settings.revision(),
            settings.fingerprint()
        );
        let state = Arc::new(Mutex::new(RuntimeState {
            runtime: SessionRuntime::new(port.clone(), 256),
            settings: port,
            staged: candidate,
            repository: FileSettingsRepository::new(root.join("unused-settings.snapshot")),
            status: "real public observation probe".to_owned(),
            market_status: None,
            futures_market_status: None,
            spot_status: None,
            open_interest_status: None,
            market_enabled: true,
        }));
        let evidence = EvidencePipeline::start(4_096);
        let projection = OperatorProjection::start();
        let observation = ObservationPipeline::linked_with_positioning_credentials(
            evidence.capture_link(),
            None,
            None,
        );
        let initial = crate::operator_snapshot::snapshot(
            &state.lock().unwrap(),
            projection.snapshot(),
            projection.drops(),
        );
        // Exact production supervision path; its legacy native thread is reaped
        // with this explicitly owned process, not claimed as gracefully joined.
        crate::workers_observer::spawn_supervision_worker(
            state.clone(),
            projection.clone(),
            evidence.clone(),
        );
        println!(
            "PUBLIC_CONFIG authority={:?} credentials=not_loaded raw_frame_count=UNAVAILABLE derived_emission_count=UNAVAILABLE",
            crate::market_adapter_authority(&state.lock().unwrap())
        );
        Self {
            root,
            settings,
            state,
            worker: MarketWorker::new(observation.clone()),
            observation,
            evidence,
            projection,
            published: RwLock::new(initial),
        }
    }

    pub(super) fn turn(&mut self) {
        self.worker.poll_retired_depth(&self.state, &self.evidence);
        if !self.state.lock().unwrap().market_enabled {
            self.worker.disabled_turn(&self.state, &self.evidence);
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        if !self.worker.apply_settings(&self.state, &self.evidence) {
            std::thread::sleep(Duration::from_millis(2));
            return;
        }
        if self.worker.active_authority.is_none() {
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        assert!(Arc::ptr_eq(
            self.worker.applied_settings_snapshot.as_ref().unwrap(),
            &self.settings
        ));
        self.worker.ensure_adapters(&self.state);
        self.worker
            .poll_sources(&self.state, &self.projection, &self.evidence);
        std::thread::sleep(Duration::from_millis(2));
    }

    pub(super) fn finish_disabled(&mut self, owner_finished: impl Fn() -> bool, deadline: Instant) {
        let mut previous = None;
        loop {
            let finished = owner_finished();
            let retired = self.worker.retired_depth_adapters.len();
            if previous != Some((finished, retired)) {
                println!("PUBLIC_RETIREMENT old_owner_finished={finished} retired_depth={retired}");
                previous = Some((finished, retired));
            }
            if finished && retired == 0 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "CLEANUP deadline: old_owner_finished={finished} retired_depth={retired}"
            );
            // Production maintains disabled Settings/ACKs on every iteration.
            // Merely draining depth cannot retry a refused ordinary-plan commit.
            self.turn();
        }
    }

    pub(super) fn disable(&mut self) {
        {
            let mut state = self.state.lock().unwrap();
            state.market_enabled = false;
            let mut candidate = state.staged.clone();
            candidate.observation_policy = ObservationPolicy::disabled();
            state.settings.apply(candidate.clone()).unwrap();
            state.staged = candidate;
            state.runtime.reconfigure_from_settings();
        }
        self.worker.disabled_turn(&self.state, &self.evidence);
        assert!(self.worker.public_adapter.is_none() && self.worker.market_adapter.is_none());
        assert!(self.worker.spot_adapter.is_none() && self.worker.interest_poller.is_none());
    }
}
