use super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use std::path::PathBuf;
mod inputs;
mod recorders;
static NEXT_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(crate) struct Fixture {
    pub(crate) settings: SharedSettingsSnapshot,
    runtime: SessionRuntime,
    owner: OpenInterestOwner,
    ingress: ObservationIngress,
    receiver: ObservationReceiver,
    audit_receiver: OpenInterestAuditReceiver,
    authority: CaptureBindingAuthority,
    base: CaptureFixture,
    cache: ObservationCache,
    recorder: Option<Arc<ObservationRecorderSet>>,
    failed: Option<ObservationRecorderSet>,
    release: Option<recorders::ReleaseGuard>,
    mode: LinkedRecorderState,
    pub(crate) root: PathBuf,
    sequence: u64,
    time_us: u64,
    last_current_us: Option<u64>,
    closed: Option<Result<(), String>>,
    pub(crate) ordinary_refusals: u64,
    pub(crate) terminal_counts: Option<[u64; 4]>,
}
impl Fixture {
    pub(crate) fn new(recording: bool) -> Self {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.current_open_interest_bridge = true;
        candidate
            .observation_policy
            .historical_open_interest_sampler = true;
        candidate.observation_policy.reference_price_bridge = true;
        candidate.observation_policy.companion_recording_enabled = recording;
        candidate.dataset_policy.enabled = recording;
        candidate.observation_policy.high_rate_queue_capacity = 32;
        candidate.dataset_policy.segment_rows = 64;
        candidate.dataset_policy.retention_segments = 2;
        let port = SettingsPort::new();
        let settings = port.apply(candidate).unwrap();
        let runtime = SessionRuntime::new(port, 32);
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let authority = CaptureBindingAuthority::default();
        let base = CaptureFixture::new(
            &settings,
            Arc::new(RwLock::new(
                crate::evidence_recorder::empty_recorder_status(),
            )),
        );
        let (ingress, receiver) = ObservationIngress::bounded_linked(
            settings.clone(),
            Some(base.link()),
            authority.clone(),
        );
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded(32, authority.clone());
        let owner = OpenInterestOwner::new(
            &settings,
            Arc::new(RwLock::new(None)),
            Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
            audit,
        );
        let cache = ObservationCache::new().begin_activation(1);
        Self {
            settings,
            runtime,
            owner,
            ingress,
            receiver,
            audit_receiver,
            authority,
            base,
            cache,
            recorder: None,
            failed: None,
            release: None,
            mode: if recording {
                LinkedRecorderState::BaseCaptureUnavailable
            } else {
                LinkedRecorderState::RecordingDisabled
            },
            root: std::env::temp_dir().join(format!(
                "v2-oi-owner-{}-{}-{}",
                std::process::id(),
                crate::now_us(),
                NEXT_ROOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            )),
            sequence: 0,
            time_us: crate::now_us(),
            last_current_us: None,
            closed: None,
            ordinary_refusals: 0,
            terminal_counts: None,
        }
    }
    pub(crate) fn submit(&mut self, item: ObservationWorkItem) -> OpenInterestObservationSnapshot {
        assert_eq!(self.ingress.try_publish(item), IngressOutcome::Accepted);
        let item = self.receiver.try_next().expect("actual bounded receiver");
        let state = item
            .capture_binding
            .recorder()
            .map_or(self.mode, Self::observed_state);
        let result = self.owner.apply(
            &item,
            crate::now_us(),
            item.capture_binding.recorder(),
            state,
        );
        // Continue the same current/quality recorder handoff used by the owner.
        if result.continue_pipeline
            && let Some(context) = result.context
            && let Some(recorder) = item.capture_binding.recorder()
        {
            let admitted = recorder.try_record_open_interest(
                item.observation,
                result.metrics,
                context,
                item.settings.clone(),
            );
            if admitted != v2_market_dataset::ObservationAdmission::Accepted {
                self.ordinary_refusals += 1;
            }
        }
        drop(item);
        self.publish()
    }
    pub(crate) fn publish(&mut self) -> OpenInterestObservationSnapshot {
        self.owner.refresh(crate::now_us());
        self.owner.sync_audit_totals(
            self.audit_receiver.accepted(),
            self.audit_receiver.dropped(),
            self.audit_receiver.unbound(),
        );
        let state = self
            .recorder
            .as_deref()
            .map_or(self.mode, Self::observed_state);
        let oi = self
            .owner
            .snapshot(self.recorder.as_deref(), state)
            .unwrap();
        assert!(
            publish_snapshot(
                &self.cache,
                &self.ingress,
                self.recorder.as_deref(),
                state,
                &self.settings,
                ObservationSnapshotState {
                    public_trades: None,
                    reference_point_witness: None,
                    oi_point_witness: Some(self.owner.point_witness()),
                    reference_witness: None,
                    rpi_fact: None,
                    top_account: None,
                    top_position: None,
                    families: &[],
                    metrics: &[],
                    reference: None,
                    open_interest: Some(oi),
                    liquidation: None,
                    global_account: None,
                    global_account_change: None,
                }
            ),
            "paired publication refused"
        );
        self.cache.try_snapshot().unwrap().open_interest.unwrap()
    }
    fn observed_state(recorder: &ObservationRecorderSet) -> LinkedRecorderState {
        use v2_market_dataset::ObservationRecorderLifecycle as Life;
        let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
        match status.lifecycle {
            Life::NeverStarted | Life::Starting => LinkedRecorderState::RecorderStartFailed,
            Life::Terminal => LinkedRecorderState::RecorderUnavailable,
            Life::Running if status.drops > 0 || status.lineage_overflow > 0 => {
                LinkedRecorderState::RecorderSaturated
            }
            Life::Running => LinkedRecorderState::Ready,
        }
    }
    pub(crate) fn recorder(&self) -> &ObservationRecorderSet {
        self.recorder.as_deref().unwrap()
    }
    pub(crate) fn published_at_us(&self) -> u64 {
        self.cache.try_snapshot().unwrap().published_at_us
    }
    pub(super) fn take_audit(
        &mut self,
    ) -> crate::observation_pipeline::open_interest_audit::HistoricalAuditItem {
        self.audit_receiver.try_next().expect("actual loss lineage")
    }
    pub(super) fn apply_audit(
        &mut self,
        item: crate::observation_pipeline::open_interest_audit::HistoricalAuditItem,
    ) {
        self.owner.apply_audit(item);
    }
    pub(crate) fn close(&mut self) -> Result<(), String> {
        if let Some(result) = &self.closed {
            return result.clone();
        }
        drop(self.release.take());
        while let Some(item) = self.audit_receiver.try_next() {
            self.owner.apply_audit(item);
        }
        assert!(self.authority.publish(None), "fixture capture revocation");
        let mut result = Ok(());
        if let Some(recorder) = self.recorder.take() {
            result = match Arc::try_unwrap(recorder) {
                Err(_) => Err("fixture retained recorder ownership".to_owned()),
                Ok(mut recorder) => {
                    let joined = recorder.close_in_place();
                    assert!(
                        recorder.shutdown_complete(),
                        "actual recorder shutdown incomplete"
                    );
                    let current = recorder.status(ObservationFamily::CurrentOpenInterest);
                    let history = recorder.status(ObservationFamily::HistoricalOpenInterest);
                    self.terminal_counts = Some([
                        current.market_records,
                        history.market_records,
                        current.drops,
                        history.drops,
                    ]);
                    joined
                }
            };
        }
        if let Some(failed) = self.failed.take() {
            let outcome = failed.close();
            if result.is_ok() {
                result = outcome;
            }
        }
        if result.is_ok() && self.root.exists() {
            result = std::fs::remove_dir_all(&self.root)
                .map_err(|error| format!("fixture cleanup {}: {error}", self.root.display()));
        }
        self.closed = Some(result.clone());
        result
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let already_closed = self.closed.is_some();
        let result = self.close();
        if !already_closed && !std::thread::panicking() {
            result.expect("unobserved fixture cleanup failure");
        }
    }
}
