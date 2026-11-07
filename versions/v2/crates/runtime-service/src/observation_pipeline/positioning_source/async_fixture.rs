//! Test-only actual asynchronous source/ingress/owner, no exchange or recording.
use super::{controller_fixture::FakeFactory, *};
use crate::observation_pipeline::{ObservationPipeline, ingress::IngressOutcome};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use v2_market_observation::{
    ObservationAvailability as A, ObservationFamily as F, ObservationSnapshot,
};
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, MarketApplyOutcome, MarketEvent, SessionRuntime,
    SettingsCandidate, SettingsPort, SourceIdentity, SourceVenue,
};
pub(crate) struct Fixture {
    pipeline: Option<ObservationPipeline>,
    coverage: receipts::Coverage,
    factory: FakeFactory,
    pub(crate) settings: SharedSettingsSnapshot,
    runtime: SessionRuntime,
    root: PathBuf,
    end: u64,
    last: Option<(Request, u64, f64)>,
    closing: bool,
    closed: bool,
    deferrals: u64,
    emission_wait_max_us: u64,
}
#[path = "async_emitter.rs"]
mod emitter;
#[path = "async_receipts.rs"]
mod receipts;
impl ObservationPipeline {
    pub(crate) fn positioning_async_fixture() -> Fixture {
        Fixture::new()
    }
}
fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !condition() {
        assert!(Instant::now() < deadline, "F1 async fixture deadline");
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Fixture {
    fn new() -> Self {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.global_account_ratio_sampler = true;
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.sampled_queue_capacity = 32;
        let settings = port.apply(c).unwrap();
        let runtime = SessionRuntime::new(port, 128);
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let root = std::env::temp_dir().join(format!(
            "v2-f1-async-absent-{}-{}",
            std::process::id(),
            crate::now_us()
        ));
        assert!(!root.try_exists().unwrap());
        let factory = FakeFactory::default();
        let p = ObservationPipeline::with_positioning_recording_root(
            root.clone(),
            None,
            Arc::new(factory.clone()),
        );
        let mut f = Self {
            pipeline: Some(p),
            coverage: receipts::Coverage::new(),
            factory,
            settings,
            runtime,
            root,
            end: crate::now_us() - 1_000,
            last: None,
            closing: false,
            closed: false,
            deferrals: 0,
            emission_wait_max_us: 0,
        };
        until(|| {
            f.coverage.begin();
            let applied = f.port().apply_settings(f.settings.clone());
            f.coverage.finish_attempt(f.pipeline.as_ref().unwrap());
            applied && f.port().ordinary_ready_for_test(&f.settings)
        });
        f.coverage.begin();
        f.port().observe_capture(true);
        until(|| f.port().maintain_positioning(f.settings.clone()));
        f.coverage.finish_attempt(f.pipeline.as_ref().unwrap());
        until(|| f.factory.counters().0 == 1);
        f.emit_at(f.end - GLOBAL_ACCOUNT_PERIOD_US, 1.0);
        f.drain(1, 0);
        f.emit_at(f.end, 4.0);
        f.drain(2, 0);
        f
    }
    fn port(&self) -> &ObservationPipeline {
        self.pipeline.as_ref().unwrap()
    }
    fn emit_at(&mut self, end: u64, ratio: f64) {
        let began = Instant::now();
        let (request, now) = loop {
            assert!(
                began.elapsed() < Duration::from_secs(2),
                "synthetic admission exhausted its separate budget"
            );
            if let Some(bound) = emitter::attempt(&self.factory, end, ratio).unwrap() {
                break bound;
            }
            self.deferrals += 1;
            std::thread::sleep(Duration::from_millis(2));
        };
        self.emission_wait_max_us = self
            .emission_wait_max_us
            .max(u64::try_from(began.elapsed().as_micros()).unwrap());
        self.last = Some((request, now, ratio));
        emitter::verify_status(&self.factory, &self.settings);
    }
    pub(crate) fn emit(&mut self, ratio: f64) {
        self.emit_at(self.end, ratio);
    }
    pub(crate) fn emission_telemetry(&self) -> (u64, u64) {
        (self.deferrals, self.emission_wait_max_us)
    }
    pub(crate) fn peer(&mut self) {
        let now = crate::now_us();
        let input = MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: self.settings.pair().as_str().into(),
                sequence: self.runtime.canonical_revision() + 1,
                event_time_us: now,
                receive_time_us: now,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            side: AggressorSide::Buy,
            price: 100.0,
            quantity: 1.0,
        });
        assert_eq!(
            self.runtime.accept_market_input(&input).unwrap(),
            MarketApplyOutcome::Accepted
        );
        assert_eq!(
            self.port()
                .try_publish_accepted_with_companion(&input, None, &self.settings),
            IngressOutcome::Accepted
        );
    }
    pub(crate) fn drain(&self, facts: u64, peers: u64) -> Arc<ObservationSnapshot> {
        let mut found = None;
        until(|| {
            let Some(s) = self.port().cache.try_snapshot() else {
                return false;
            };
            let f1 = &s.families[usize::from(F::GlobalAccountRatio.code() - 1)];
            let count = f1.observed;
            assert!(
                count <= facts && s.families[0].observed <= peers,
                "duplicate async receipt"
            );
            let ready = facts < 2
                || s.global_account_change
                    .is_some_and(|v| v.availability == A::Authoritative);
            if count == facts
                && s.families[0].observed == peers
                && ready
                && f1.telemetry.queue_depth == 0
                && s.families[0].telemetry.queue_depth == 0
            {
                found = Some(s);
                true
            } else {
                false
            }
        });
        found.unwrap()
    }
    pub(crate) fn verify(&self, s: &ObservationSnapshot, facts: u64, peers: u64) {
        let (request, received, ratio) = self.last.unwrap();
        let raw = s.global_account.unwrap();
        let change = s.global_account_change.unwrap();
        let last = raw.latest.unwrap();
        assert_eq!(
            (raw.availability, change.availability),
            (A::Authoritative, A::Authoritative)
        );
        assert_eq!((raw.reported_receipts, raw.distinct_periods), (facts, 2));
        assert_eq!(last.details.request_sequence, request.request_sequence);
        assert_eq!(last.details.period_end_us, self.end);
        assert_eq!(last.details.long_short_ratio, ratio);
        assert_eq!(last.details.request_started_us, received - 1);
        assert_eq!(last.header.sample.receive_time_us, received);
        assert_eq!(last.header.sample.event_time_us, self.end);
        assert_eq!(
            last.header.sample.source.source_generation,
            request.sampler_generation
        );
        assert_eq!(
            (
                last.header.sample.source.settings_revision,
                last.header.sample.source.settings_fingerprint
            ),
            (self.settings.revision(), self.settings.fingerprint())
        );
        assert_eq!(
            (s.settings_revision, s.settings_fingerprint),
            (self.settings.revision(), self.settings.fingerprint())
        );
        assert_eq!(change.series.current.unwrap().fact, last);
        assert_eq!(change.series.value, Some(ratio - 1.0));
        assert_eq!(change.series.assessed_at_us, raw.assessed_at_us);
        assert!(change.application_ordinal.unwrap() >= facts);
        for (index, expected) in [
            (usize::from(F::GlobalAccountRatio.code() - 1), facts),
            (0, peers),
        ] {
            let f = &s.families[index];
            assert_eq!((f.observed, f.lost), (expected, 0));
            assert_eq!(f.telemetry.queue_depth, 0);
            assert!(f.telemetry.queue_high_water <= f.telemetry.queue_capacity);
            assert!(f.telemetry.queue_age_max_us < 50_000);
            assert!(f.telemetry.processing_latency_max_us < 5_000);
            assert!(!f.telemetry.recorder_available);
            assert_eq!(f.telemetry.recorder_records, 0);
        }
        assert_eq!(
            s.families[usize::from(F::GlobalAccountRatio.code() - 1)]
                .telemetry
                .queue_capacity,
            32
        );
    }
    pub(crate) fn finish(&mut self) -> (u64, u64) {
        if self.closed {
            return (0, 0);
        }
        assert!(!self.closing, "previous async cleanup failed");
        self.closing = true;
        let covered = self.coverage.known();
        let final_captured = self
            .pipeline
            .as_ref()
            .is_some_and(|p| self.coverage.capture_final(p));
        let start = Instant::now();
        if let Some(p) = self.pipeline.take() {
            p.observe_capture(false);
            assert!(
                p.positioning_supervisor.stop().complete,
                "F1 source retirement incomplete"
            );
            drop(p);
        }
        let drop_us = u64::try_from(start.elapsed().as_micros()).unwrap();
        let waiting = Instant::now();
        self.coverage.verify_closed();
        assert_eq!(
            (self.factory.counters().0, self.factory.counters().1),
            (1, 1)
        );
        assert!(
            !self.root.try_exists().unwrap(),
            "recordingOFF created a root"
        );
        assert!(
            covered && final_captured,
            "incomplete receipt coverage forbids certification"
        );
        self.closed = true;
        (
            drop_us,
            u64::try_from(waiting.elapsed().as_micros()).unwrap(),
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let panicking = std::thread::panicking();
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.finish())) {
            if panicking {
                eprintln!("F1 async fixture cleanup failed during unwind");
            } else {
                std::panic::resume_unwind(e);
            }
        }
    }
}
