//! Deterministic in-memory source: no socket, files, credentials or worker pool.
use super::factory::{StartFailure, TopSampler, TopSamplerFactory};
use super::*;
use std::collections::VecDeque;
use v2_market_data_binance::{
    SampledWorkerReason as R, SampledWorkerState as S, SampledWorkerStatus,
    positioning::TopTraderPositionRatioSample,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[derive(Clone, Default)]
pub(in crate::observation_pipeline) struct FakeFactory {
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
    pub(super) inflight: Option<Request>,
    pub(super) status: Option<SampledWorkerStatus>,
}
#[derive(Clone)]
pub(super) struct Started {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) generation: u64,
    pub(super) custody: Arc<dyn TopTraderPositionRequestCustody>,
}
struct FakeSampler {
    state: Arc<Mutex<FakeState>>,
    custody: Arc<dyn TopTraderPositionRequestCustody>,
    stopped: bool,
}
impl TopSamplerFactory for FakeFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn TopTraderPositionRequestCustody>,
    ) -> Result<Box<dyn TopSampler>, StartFailure> {
        let mut state = self.state.lock().unwrap();
        state.starts += 1;
        if state.fail_start {
            return Err(StartFailure::StartFailed);
        }
        state.latest = Some(Started {
            settings: settings.clone(),
            generation,
            custody: custody.clone(),
        });
        state.status = Some(SampledWorkerStatus {
            family: "top-trader-position-ratio",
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
impl TopSampler for FakeSampler {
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
        let (outputs, inflight) = {
            let mut s = self.state.lock().unwrap();
            s.stops += 1;
            (s.outputs.drain(..).collect::<Vec<_>>(), s.inflight.take())
        };
        if let Some(request) = inflight {
            self.custody.request_failed(
                request,
                TopTraderPositionRequestFailure::AccessRejected {
                    rotation_generation: 7,
                },
            );
        }
        for r in outputs {
            self.custody
                .output_refused(r, TopTraderPositionOutputRefusal::ShutdownRetired);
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
    pub(in crate::observation_pipeline) fn counters(&self) -> (u64, u64, u64) {
        let state = self.state.lock().unwrap();
        (state.starts, state.stops, state.polls)
    }
    pub(in crate::observation_pipeline) fn emit(
        &self,
        now: u64,
        ratio: f64,
    ) -> Result<Request, Error> {
        self.emit_period(now, now - 10, ratio)
    }
    pub(in crate::observation_pipeline) fn emit_period(
        &self,
        now: u64,
        end: u64,
        ratio: f64,
    ) -> Result<Request, Error> {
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
            period_us: TOP_TRADER_POSITION_PERIOD_US,
            source_revision: 999,
            source_fingerprint: 0,
            sampler_generation: started.generation,
            request_sequence: sequence,
            access: v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
                rotation_generation: 7,
            },
        };
        let p = match started.custody.try_bind(request)? {
            v2_market_data_binance::positioning::TopTraderPositionRequestAdmission::Bound(p) => p,
            v2_market_data_binance::positioning::TopTraderPositionRequestAdmission::Deferred => {
                return Err(Error::Unavailable);
            }
        };
        request.source_revision = p.source_revision;
        request.source_fingerprint = p.source_fingerprint;
        let value = Response::Reported(TopTraderPositionRatioSample {
            request,
            long_short_ratio: ratio,
            long_position_fraction: 0.6,
            short_position_fraction: 0.3,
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
    c.observation_policy.top_trader_position_ratio_sampler = true;
    c.observation_policy.sampled_queue_capacity = capacity;
    let s = port.apply(c).unwrap();
    (port, s)
}

impl FakeFactory {
    pub(in crate::observation_pipeline) fn reject_access(&self) {
        let (started, sequence) = {
            let s = self.state.lock().unwrap();
            (
                s.latest.clone().unwrap(),
                s.status.as_ref().unwrap().request_sequence + 1,
            )
        };
        let mut req = Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(started.settings.pair().as_str()).unwrap(),
            period_us: TOP_TRADER_POSITION_PERIOD_US,
            source_revision: 0,
            source_fingerprint: 0,
            sampler_generation: started.generation,
            request_sequence: sequence,
            access: v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
                rotation_generation: 7,
            },
        };
        let v2_market_data_binance::positioning::TopTraderPositionRequestAdmission::Bound(
            provenance,
        ) = started.custody.try_bind(req).unwrap()
        else {
            panic!("fixture deferred")
        };
        req.source_revision = provenance.source_revision;
        req.source_fingerprint = provenance.source_fingerprint;
        {
            let mut s = self.state.lock().unwrap();
            let status = s.status.as_mut().unwrap();
            status.request_sequence = sequence;
            status.requests += 1;
        }
        started.custody.request_failed(
            req,
            TopTraderPositionRequestFailure::AccessRejected {
                rotation_generation: 7,
            },
        );
    }
}

impl FakeFactory {
    pub(super) fn prepare_inflight(&self) -> Request {
        let (started, sequence) = {
            let s = self.state.lock().unwrap();
            (
                s.latest.clone().unwrap(),
                s.status.as_ref().unwrap().request_sequence + 1,
            )
        };
        let mut req = Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(started.settings.pair().as_str()).unwrap(),
            period_us: TOP_TRADER_POSITION_PERIOD_US,
            source_revision: 0,
            source_fingerprint: 0,
            sampler_generation: started.generation,
            request_sequence: sequence,
            access: v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
                rotation_generation: 7,
            },
        };
        let v2_market_data_binance::positioning::TopTraderPositionRequestAdmission::Bound(
            provenance,
        ) = started.custody.try_bind(req).unwrap()
        else {
            panic!("fixture deferred")
        };
        req.source_revision = provenance.source_revision;
        req.source_fingerprint = provenance.source_fingerprint;
        let mut s = self.state.lock().unwrap();
        assert!(s.inflight.is_none());
        s.inflight = Some(req);
        let status = s.status.as_mut().unwrap();
        status.request_sequence = sequence;
        status.requests += 1;
        req
    }
}

impl FakeFactory {
    pub(in crate::observation_pipeline) fn shares_settings(
        &self,
        s: &SharedSettingsSnapshot,
    ) -> bool {
        self.state
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .is_some_and(|v| Arc::ptr_eq(&v.settings, s))
    }
}
