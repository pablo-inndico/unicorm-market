//! Test-only real F3 ingress/owner/paired-cache fixture; no provider or recording.
use super::{OwnerState, ProcessingDisposition};
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress},
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::sync::{Arc, RwLock, atomic::AtomicBool};
use v2_market_observation::{ObservationAvailability as A, ObservationFamily, ObservationPayload};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
#[path = "top_position_owner_load_inputs.rs"]
mod inputs;
use inputs::observation;
#[path = "top_position_owner_saturation_spec.rs"]
mod saturation;
use crate::observation_pipeline::{
    ObservationPipeline,
    mapper::{self, ObservationWorkItem},
};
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
    pub(crate) fn top_position_owner_load_fixture() -> Fixture {
        Fixture::new()
    }
}
impl Fixture {
    fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.top_trader_position_ratio_sampler = true;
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
        let quality = observation(&f.settings, true);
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
    fn fact(&mut self, end: u64, ratio: f64) -> TypedObservation {
        self.sequence += 1;
        let mut o = observation(&self.settings, false);
        o.header.sample.event_time_us = end;
        let ObservationPayload::TopTraderPositionRatioDetails(ref mut v) = o.payload else {
            unreachable!()
        };
        v.period_end_us = end;
        v.long_short_ratio = ratio;
        v.request_sequence = self.sequence;
        o
    }
    pub(crate) fn prepare(&mut self, ratio: f64) -> TypedObservation {
        self.fact(self.end, ratio)
    }
    #[allow(
        clippy::result_large_err,
        reason = "Measure the actual inline preserving API without a test-only retry allocation."
    )]
    pub(crate) fn admit(
        &self,
        value: TypedObservation,
    ) -> Result<(), (IngressOutcome, ObservationWorkItem)> {
        let item = mapper::direct_work_item(value, &self.settings).expect("valid typed F3 input");
        self.retry(item)
    }
    #[allow(
        clippy::result_large_err,
        reason = "Preserve the actual inline retained work item without allocation."
    )]
    fn retry(
        &self,
        item: ObservationWorkItem,
    ) -> Result<(), (IngressOutcome, ObservationWorkItem)> {
        self.state().ingress.try_publish_top_position(item)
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
        let publication = s.top_position.as_ref().expect("missing F3 publication");
        let raw = publication.raw;
        let change = publication.change;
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
        let family = &s.families[usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1)];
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
        assert!(!self.closing, "previous F3 fixture cleanup failed");
        self.closing = true;
        if let Some(mut state) = self.owner.take() {
            state.ingress.close();
            while let Some(item) = state.receiver.try_next() {
                state.current = Some(item);
                assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while !state.shutdown_step(&mut |_| {}) {
                assert!(Instant::now() < deadline, "F3 fixture shutdown deadline");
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
                eprintln!("F3 fixture cleanup failed during unwind");
            } else {
                std::panic::resume_unwind(e);
            }
        }
    }
}

#[path = "top_position_recording_isolation_spec.rs"]
mod recording_isolation;

#[path = "top_position_wire_load_spec.rs"]
mod wire_load;
