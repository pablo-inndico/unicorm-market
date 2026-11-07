//! Deterministic in-memory source: no socket, files, credentials or worker pool.
use super::factory::{GlobalSampler, GlobalSamplerFactory, StartFailure};
use super::*;
use std::collections::VecDeque;
use v2_market_data_binance::{
    SampledWorkerReason as R, SampledWorkerState as S, SampledWorkerStatus,
    positioning::GlobalAccountRatioSample,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[derive(Clone, Default)]
pub(super) struct FakeFactory {
    pub(super) state: Arc<Mutex<FakeState>>,
}
#[derive(Default)]
pub(super) struct FakeState {
    pub(super) starts: u64,
    pub(super) stops: u64,
    pub(super) polls: u64,
    pub(super) fail_start: bool,
    pub(super) latest: Option<Started>,
    pub(super) outputs: VecDeque<Response>,
    pub(super) status: Option<SampledWorkerStatus>,
}
#[derive(Clone)]
pub(super) struct Started {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) generation: u64,
    pub(super) custody: Arc<dyn GlobalAccountRequestCustody>,
}
struct FakeSampler {
    state: Arc<Mutex<FakeState>>,
    custody: Arc<dyn GlobalAccountRequestCustody>,
    stopped: bool,
}
impl GlobalSamplerFactory for FakeFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        let mut state = self.state.lock().unwrap();
        state.starts += 1;
        if state.fail_start {
            return Err(StartFailure);
        }
        state.latest = Some(Started {
            settings: settings.clone(),
            generation,
            custody: custody.clone(),
        });
        state.status = Some(SampledWorkerStatus {
            family: "global-account-ratio",
            state: S::Starting,
            reason: R::None,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: generation,
            request_sequence: 0,
            requests: 0,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 0,
            unavailable_reason: None,
        });
        Ok(Box::new(FakeSampler {
            state: self.state.clone(),
            custody,
            stopped: false,
        }))
    }
}
impl GlobalSampler for FakeSampler {
    fn poll(&mut self) -> Result<Option<Response>, ()> {
        let mut state = self.state.lock().unwrap();
        state.polls += 1;
        let value = state.outputs.pop_front();
        let depth = state.outputs.len();
        state.status.as_mut().unwrap().queue_depth = depth;
        Ok(value)
    }
    fn status(&self) -> SampledWorkerStatus {
        self.state.lock().unwrap().status.clone().unwrap()
    }
    fn shutdown(&mut self) -> Result<(), ()> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        let outputs = {
            let mut s = self.state.lock().unwrap();
            s.stops += 1;
            s.outputs.drain(..).collect::<Vec<_>>()
        };
        for r in outputs {
            self.custody
                .output_refused(r, GlobalAccountOutputRefusal::ShutdownRetired);
        }
        self.custody.retire();
        Ok(())
    }
}
impl Drop for FakeSampler {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
impl FakeFactory {
    pub(super) fn counters(&self) -> (u64, u64, u64) {
        let state = self.state.lock().unwrap();
        (state.starts, state.stops, state.polls)
    }
    pub(super) fn emit(&self, now: u64, ratio: f64) -> Result<Request, Error> {
        self.emit_period(now, now - 10, ratio)
    }
    pub(super) fn emit_period(&self, now: u64, end: u64, ratio: f64) -> Result<Request, Error> {
        let (started, sequence) = {
            let s = self.state.lock().unwrap();
            (
                s.latest.clone().expect("source must start"),
                s.status.as_ref().unwrap().request_sequence + 1,
            )
        };
        let mut request = Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(started.settings.candidate().pair().as_str()).unwrap(),
            period_us: GLOBAL_ACCOUNT_PERIOD_US,
            source_revision: 999,
            source_fingerprint: 0,
            sampler_generation: started.generation,
            request_sequence: sequence,
        };
        let p = started.custody.bind(request)?;
        request.source_revision = p.source_revision;
        request.source_fingerprint = p.source_fingerprint;
        let value = Response::Reported(GlobalAccountRatioSample {
            request,
            long_short_ratio: ratio,
            long_account_fraction: 0.6,
            short_account_fraction: 0.3,
            period_end_us: end,
            request_started_us: now - 1,
            received_at_us: now,
        });
        let mut s = self.state.lock().unwrap();
        s.outputs.push_back(value);
        let depth = s.outputs.len();
        let status = s.status.as_mut().unwrap();
        status.state = S::Healthy;
        status.reason = R::None;
        status.source_revision = p.source_revision;
        status.source_fingerprint = p.source_fingerprint;
        status.request_sequence = sequence;
        status.requests += 1;
        status.queue_depth = depth;
        status.queue_high_water = status.queue_high_water.max(depth);
        Ok(request)
    }
}
pub(super) fn settings(capacity: usize) -> (SettingsPort, SharedSettingsSnapshot) {
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.sampled_queue_capacity = capacity;
    let s = port.apply(c).unwrap();
    (port, s)
}

pub(super) struct BoundStartFailure;
impl GlobalSamplerFactory for BoundStartFailure {
    fn start(
        &self,
        _: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        let mut request = super::fixture::request(1);
        request.sampler_generation = generation;
        custody.bind(request).map_err(|_| StartFailure)?;
        Err(StartFailure)
    }
}

#[test]
fn provenance_rotation_keeps_the_sampler_and_never_restamps_old_responses() {
    use super::{
        control::{CaptureAuthority, PositioningPlan},
        controller::Controller,
        retirement::Disposition,
    };
    use crate::observation_pipeline::ingress::ObservationIngress;
    use v2_market_observation::ObservationPayload;
    let (port, first) = settings(4);
    let authority = Arc::new(CaptureAuthority::default());
    let factory = FakeFactory::default();
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    let (a, _rx) = ObservationIngress::bounded(first.clone());
    controller.update_target(PositioningPlan::new(
        first.clone(),
        authority.observe(true),
        Some(a),
    ));
    controller.tick(1000);
    let old = factory.emit(1100, 2.0).unwrap();
    let mut candidate = first.candidate().clone();
    candidate.leverage = 2.0;
    let next = port.apply(candidate).unwrap();
    let (b, mut rx) = ObservationIngress::bounded(next.clone());
    controller.update_target(PositioningPlan::new(
        next.clone(),
        authority.token(),
        Some(b),
    ));
    controller.tick(1101);
    assert!(
        controller
            .ledger()
            .entries()
            .any(|e| e.request == old && e.disposition == Disposition::SettingsSuperseded)
    );
    let current = factory.emit(1200, 3.0).unwrap();
    assert_eq!(
        (current.source_revision, current.source_fingerprint),
        (next.revision(), next.fingerprint())
    );
    controller.tick(1201);
    let value = rx.try_next().unwrap();
    assert!(Arc::ptr_eq(&value.settings, &next));
    assert!(
        matches!(value.observation.payload, ObservationPayload::GlobalAccountRatioDetails(v) if v.long_short_ratio == 3.0)
    );
    assert_eq!(factory.counters().0, 1);
    assert_eq!(factory.counters().1, 0);
}

#[test]
fn failed_factory_classifies_every_binding_before_releasing_custody() {
    use super::{
        control::{CaptureAuthority, PositioningPlan},
        controller::Controller,
    };
    use crate::observation_pipeline::ingress::ObservationIngress;
    let (_, settings) = settings(4);
    let authority = Arc::new(CaptureAuthority::default());
    let (ingress, _rx) = ObservationIngress::bounded(settings.clone());
    let plan = PositioningPlan::new(settings, authority.observe(true), Some(ingress));
    let mut controller = Controller::new(Arc::new(BoundStartFailure), authority);
    controller.update_target(plan);
    controller.tick(1000);
    let summary = controller.summary();
    assert_eq!(
        summary.generation, 1,
        "failed factory custody was not classified"
    );
    assert!(summary.classified);
    assert!(
        !summary.complete,
        "unresolved bound request cannot be silently complete"
    );
    assert!(summary.unknown_incidents > 0);
    assert_eq!(controller.ledger().entries().count(), 1);
}

pub(super) fn fact(
    s: &SharedSettingsSnapshot,
    generation: u64,
    now: u64,
) -> v2_market_observation::TypedObservation {
    let mut request = super::fixture::request(1);
    request.sampler_generation = generation;
    request.source_revision = s.revision();
    request.source_fingerprint = s.fingerprint();
    super::mapping::response(
        Response::Reported(GlobalAccountRatioSample {
            request,
            long_short_ratio: 2.5,
            long_account_fraction: 0.6,
            short_account_fraction: 0.3,
            period_end_us: now - 10,
            request_started_us: now - 1,
            received_at_us: now,
        }),
        s,
        1,
        now,
    )
    .unwrap()
}
