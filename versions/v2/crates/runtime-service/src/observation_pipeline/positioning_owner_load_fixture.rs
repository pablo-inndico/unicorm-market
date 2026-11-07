//! Test-only real F1 ingress/owner/paired-cache fixture; no provider or recording.
use super::*;
use crate::observation_pipeline::{ObservationPipeline, mapper::ObservationWorkItem};
use std::time::{Duration, Instant};
use v2_market_observation::{ObservationSnapshot, TypedObservation};
const PERIOD: u64 = 300_000_000;
pub(crate) struct Fixture {
    owner: Option<OwnerState>,
    history: Option<Arc<OpenInterestHistorySupervisor>>,
    pub(crate) settings: SharedSettingsSnapshot,
    end: u64,
    sequence: u64,
    closing: bool,
    closed: bool,
}
impl ObservationPipeline {
    pub(crate) fn positioning_owner_load_fixture() -> Fixture {
        Fixture::new()
    }
}
impl Fixture {
    fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.global_account_ratio_sampler = true;
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.sampled_queue_capacity = 32;
        let settings = SettingsPort::new().apply(c).unwrap();
        let authority = CaptureBindingAuthority::default();
        let (ingress, receiver) =
            ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
            4,
            authority.clone(),
            ingress.publication_gate(),
        );
        let history = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
        let context = ObservationOwnerContext {
            recording_root: None,
            base_recorder_status: None,
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: history.clone(),
            audit_ingress: audit,
            audit_receiver,
            capture_authority: authority,
        };
        let state = OwnerState::new(
            receiver,
            ingress,
            settings.clone(),
            ObservationCache::new(),
            Arc::new(AtomicBool::new(true)),
            context,
        );
        let mut f = Self {
            owner: Some(state),
            history: Some(history),
            settings,
            end: crate::now_us() - 1_000,
            sequence: 0,
            closing: false,
            closed: false,
        };
        for (end, ratio) in [(f.end - PERIOD, 1.0), (f.end, 4.0)] {
            let item = f.fact(end, ratio);
            f.admit(item).unwrap();
            assert!(f.consume());
        }
        let quality =
            mapper::direct_work_item(observation(&f.settings, true), &f.settings).unwrap();
        f.admit(quality).unwrap();
        assert!(f.consume());
        let initial = f.publish();
        f.verify(&initial, 2, 4.0);
        f
    }
    fn state(&self) -> &OwnerState {
        self.owner.as_ref().unwrap()
    }
    fn state_mut(&mut self) -> &mut OwnerState {
        self.owner.as_mut().unwrap()
    }
    fn fact(&mut self, end: u64, ratio: f64) -> ObservationWorkItem {
        self.sequence += 1;
        let mut o = observation(&self.settings, false);
        o.header.sample.event_time_us = end;
        let ObservationPayload::GlobalAccountRatioDetails(ref mut v) = o.payload else {
            unreachable!()
        };
        v.period_end_us = end;
        v.long_short_ratio = ratio;
        v.request_sequence = self.sequence;
        mapper::direct_work_item(o, &self.settings).unwrap()
    }
    pub(crate) fn prepare(&mut self, ratio: f64) -> ObservationWorkItem {
        self.fact(self.end, ratio)
    }
    #[allow(
        clippy::result_large_err,
        reason = "Measure the actual inline preserving API without a test-only retry allocation."
    )]
    pub(crate) fn admit(
        &self,
        item: ObservationWorkItem,
    ) -> Result<(), (IngressOutcome, ObservationWorkItem)> {
        self.state().ingress.try_publish_positioning(item)
    }
    fn consume(&mut self) -> bool {
        let s = self.state_mut();
        s.current = s.receiver.try_next();
        if s.current.is_none() {
            return false;
        }
        assert!(Arc::ptr_eq(
            &s.current.as_ref().unwrap().settings,
            &s.settings
        ));
        assert!(s.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
        true
    }
    pub(crate) fn process(&mut self) -> Arc<ObservationSnapshot> {
        assert!(self.consume());
        self.publish()
    }
    fn publish(&mut self) -> Arc<ObservationSnapshot> {
        self.state_mut().publish();
        self.state().cache.try_snapshot().unwrap()
    }
    pub(crate) fn verify(&self, s: &ObservationSnapshot, facts: u64, ratio: f64) {
        let raw = s.global_account.unwrap();
        let change = s.global_account_change.unwrap();
        let last = raw.latest.unwrap();
        assert_eq!(raw.availability, A::Authoritative);
        assert_eq!(change.availability, A::Authoritative);
        assert_eq!(change.series.value, Some(ratio - 1.0));
        assert_eq!(last.details.long_short_ratio, ratio);
        assert_eq!(last.details.period_end_us, self.end);
        assert_eq!(last.details.request_sequence, facts);
        assert_eq!(raw.reported_receipts, facts);
        assert_eq!(raw.distinct_periods, 2);
        assert_eq!(change.application_ordinal, Some(facts + 1));
        assert_eq!(raw.assessed_at_us, change.series.assessed_at_us);
        assert_eq!(change.series.current.unwrap().fact, last);
        assert!(last.header.sample.receive_time_us <= raw.assessed_at_us);
        assert_eq!(
            (s.settings_revision, s.settings_fingerprint),
            (self.settings.revision(), self.settings.fingerprint())
        );
        assert_eq!(
            (
                last.header.sample.source.settings_revision,
                last.header.sample.source.settings_fingerprint
            ),
            (self.settings.revision(), self.settings.fingerprint())
        );
        let family = &s.families[usize::from(ObservationFamily::GlobalAccountRatio.code() - 1)];
        assert_eq!((family.observed, family.lost), (facts, 0));
        assert_eq!(family.telemetry.queue_capacity, 32);
        assert!(!family.telemetry.recorder_available);
        assert_eq!(family.telemetry.recorder_records, 0);
        assert!(Arc::ptr_eq(&self.state().settings, &self.settings));
    }
    pub(crate) fn close(&mut self) {
        if self.closed {
            return;
        }
        assert!(!self.closing, "previous F1 fixture cleanup failed");
        self.closing = true;
        if let Some(mut state) = self.owner.take() {
            state.ingress.close();
            while let Some(item) = state.receiver.try_next() {
                state.current = Some(item);
                assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while !state.shutdown_step(&mut |_| {}) {
                assert!(Instant::now() < deadline, "F1 fixture shutdown deadline");
                std::thread::yield_now();
            }
            assert_eq!(state.child_result.as_ref(), Some(&Ok(())));
            assert!(state.recorder.recorder.is_none());
            drop(state);
        }
        if let Some(history) = self.history.take() {
            assert_eq!(Arc::strong_count(&history), 1);
            drop(
                Arc::try_unwrap(history)
                    .ok()
                    .expect("exclusive idle history owner"),
            );
        }
        self.closed = true;
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let panicking = std::thread::panicking();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.close()));
        drop(self.history.take());
        if let Err(e) = result {
            if panicking {
                eprintln!("F1 fixture cleanup failed during unwind");
            } else {
                std::panic::resume_unwind(e);
            }
        }
    }
}
#[test]
#[ignore = "owned native fixture; exact serial resource admission required"]
fn full_f1_partition_preserves_pending_and_processes_a_healthy_trade_peer() {
    use v2_market_observation::TradeSide;
    let mut f = Fixture::new();
    for _ in 0..32 {
        let item = f.prepare(4.0);
        f.admit(item).unwrap();
    }
    let pending = f.prepare(5.0);
    let original: TypedObservation = pending.observation;
    let (outcome, pending) = f.admit(pending).unwrap_err();
    assert_eq!(outcome, IngressOutcome::Full);
    assert_eq!(pending.observation, original);
    assert!(Arc::ptr_eq(&pending.settings, &f.settings));
    let before = f.state().ingress.snapshot();
    let t = before
        .family(ObservationFamily::GlobalAccountRatio)
        .unwrap();
    assert_eq!(
        (t.capacity, t.depth, t.high_water, t.drops),
        (32, 32, 32, 0)
    );
    assert!(t.authoritative);
    let mut peer = observation(&f.settings, false);
    peer.header.family = ObservationFamily::ExecutedTrade;
    peer.header.data_class = DataClass::DirectMarketEvent;
    peer.header.sample.source.route = SourceRoute::FuturesPublicTrade;
    peer.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: 100.0,
        total_quantity: 1.0,
    };
    let item = mapper::direct_work_item(peer, &f.settings).unwrap();
    assert_eq!(
        f.state().ingress.try_publish(item),
        IngressOutcome::Accepted
    );
    for _ in 0..6 {
        assert!(f.consume());
        if f.state().families[0].observed == 1 {
            break;
        }
    }
    assert_eq!(
        f.state().families[0].observed,
        1,
        "healthy peer must progress before F1 drains"
    );
    assert!(
        f.state()
            .ingress
            .snapshot()
            .family(ObservationFamily::GlobalAccountRatio)
            .unwrap()
            .depth
            > 0
    );
    while f.consume() {}
    assert_eq!(f.publish().families[0].observed, 1);
    f.admit(pending).unwrap();
    let snapshot = f.process();
    f.verify(&snapshot, 35, 5.0);
    assert_eq!(snapshot.families[0].observed, 1);
    assert!(f.state().ingress.take_losses().is_empty());
    f.close();
    assert!(f.closed && f.owner.is_none() && f.history.is_none());
}
