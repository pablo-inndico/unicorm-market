//! Finite test backend for the existing credential-free F1 port.
use crate::observation_pipeline::positioning_source::factory::{
    GlobalSampler, GlobalSamplerFactory, StartFailure,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use v2_market_data_binance::positioning::{
    GLOBAL_ACCOUNT_PERIOD_US, GlobalAccountOutputRefusal, GlobalAccountRatioRequest as Request,
    GlobalAccountRatioResponse as Response, GlobalAccountRatioSample,
    GlobalAccountRequestAdmission, GlobalAccountRequestCustody,
};
use v2_market_data_binance::{
    AdapterPairIdentity, FuturesMarketFamily, SampledWorkerReason as R, SampledWorkerState as S,
    SampledWorkerStatus,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone)]
pub(super) struct Factory {
    expected: SharedSettingsSnapshot,
    output_limit: usize,
    state: Arc<Mutex<State>>,
}
#[derive(Default)]
struct State {
    generation: u64,
    sequence: u64,
    starts: u64,
    stops: u64,
    outputs: VecDeque<Response>,
    custody: Option<Arc<dyn GlobalAccountRequestCustody>>,
}
struct Sampler {
    factory: Factory,
    custody: Arc<dyn GlobalAccountRequestCustody>,
    stopped: bool,
}
impl Factory {
    pub(super) fn new(expected: SharedSettingsSnapshot) -> Self {
        Self {
            expected,
            output_limit: 2,
            state: Arc::new(Mutex::new(State {
                outputs: VecDeque::with_capacity(2),
                ..Default::default()
            })),
        }
    }
    pub(super) fn with_output_limit(expected: SharedSettingsSnapshot, limit: usize) -> Self {
        assert!((2..=32).contains(&limit));
        let mut factory = Self::new(expected);
        factory.output_limit = limit;
        factory.state.lock().unwrap().outputs.reserve(limit);
        factory
    }
    pub(super) fn starts(&self) -> u64 {
        self.state.lock().unwrap().starts
    }
    pub(super) fn stops(&self) -> u64 {
        self.state.lock().unwrap().stops
    }
    pub(super) fn emit(&self, now: u64, end: u64, ratio: f64) -> bool {
        let (custody, generation, sequence) = {
            let state = self.state.lock().unwrap();
            let Some(custody) = state.custody.clone() else {
                return false;
            };
            (custody, state.generation, state.sequence + 1)
        };
        let mut request = Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(self.expected.pair().as_str()).unwrap(),
            period_us: GLOBAL_ACCOUNT_PERIOD_US,
            source_revision: self.expected.revision(),
            source_fingerprint: self.expected.fingerprint(),
            sampler_generation: generation,
            request_sequence: sequence,
        };
        let Ok(GlobalAccountRequestAdmission::Bound(provenance)) = custody.try_bind(request) else {
            return false;
        };
        assert_eq!(provenance.source_revision, self.expected.revision());
        assert_eq!(provenance.source_fingerprint, self.expected.fingerprint());
        request.source_revision = provenance.source_revision;
        request.source_fingerprint = provenance.source_fingerprint;
        let mut state = self.state.lock().unwrap();
        assert!(
            state.outputs.len() < self.output_limit,
            "finite F1 fixture output limit"
        );
        state
            .outputs
            .push_back(Response::Reported(GlobalAccountRatioSample {
                request,
                long_short_ratio: ratio,
                long_account_fraction: 0.6,
                short_account_fraction: 0.3,
                period_end_us: end,
                request_started_us: now - 1,
                received_at_us: now,
            }));
        state.sequence = sequence;
        true
    }
}
impl GlobalSamplerFactory for Factory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        assert!(
            Arc::ptr_eq(settings, &self.expected),
            "F1 received another Settings allocation"
        );
        let mut state = self.state.lock().unwrap();
        state.starts += 1;
        state.generation = generation;
        state.custody = Some(custody.clone());
        Ok(Box::new(Sampler {
            factory: self.clone(),
            custody,
            stopped: false,
        }))
    }
}
impl GlobalSampler for Sampler {
    fn poll(&mut self) -> Result<Option<Response>, ()> {
        Ok(self.factory.state.lock().unwrap().outputs.pop_front())
    }
    fn status(&self) -> SampledWorkerStatus {
        let state = self.factory.state.lock().unwrap();
        SampledWorkerStatus {
            family: "global-account-ratio",
            state: if state.sequence == 0 {
                S::Starting
            } else {
                S::Healthy
            },
            reason: R::None,
            source_revision: self.factory.expected.revision(),
            source_fingerprint: self.factory.expected.fingerprint(),
            sampler_generation: state.generation,
            request_sequence: state.sequence,
            requests: state.sequence,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: state.outputs.len(),
            queue_high_water: usize::from(state.sequence > 0),
            dropped_outputs: 0,
            backoff_us: 0,
            unavailable_reason: None,
        }
    }
    fn shutdown(&mut self) -> Result<(), ()> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        let outputs = {
            let mut state = self.factory.state.lock().unwrap();
            state.stops += 1;
            state.custody = None;
            state.outputs.drain(..).collect::<Vec<_>>()
        };
        for output in outputs {
            self.custody
                .output_refused(output, GlobalAccountOutputRefusal::ShutdownRetired);
        }
        self.custody.retire();
        Ok(())
    }
}
impl Drop for Sampler {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Retry only the existing port's unbound Deferred outcome, with fixed input
/// clocks/identity and bounded actual-plan maintenance; never repeat a bound fact.
pub(super) fn admit<T, E: std::fmt::Debug + PartialEq>(
    kernel: &super::kernel::Kernel,
    pipeline: &crate::observation_pipeline::ObservationPipeline,
    deferred: E,
    mut send: impl FnMut() -> Result<T, E>,
) {
    super::ownership::until("sampled request admission", || {
        if !kernel.plan(pipeline) {
            return false;
        }
        match send() {
            Ok(_) => true,
            Err(error) if error == deferred => false,
            Err(error) => panic!("unexpected sampled admission failure: {error:?}"),
        }
    });
}

/// The existing published recorder-ready state follows capture-authority
/// publication. Observe it before enabling sampled capture; do not replay facts.
pub(super) fn recorders_ready(pipeline: &crate::observation_pipeline::ObservationPipeline) -> bool {
    use crate::observation_pipeline::rpi_depth_status::RpiDepthStateCacheRead;
    use v2_market_observation::ObservationFamily as F;
    let Some(s) = pipeline.snapshot() else {
        return false;
    };
    let ordinary = [
        F::ExecutedTrade,
        F::ReferencePrice,
        F::ForcedLiquidation,
        F::CurrentOpenInterest,
        F::GlobalAccountRatio,
        F::TopTraderAccountRatio,
        F::TopTraderPositionRatio,
        F::FundingPolicy,
        F::ProviderBasis,
    ]
    .iter()
    .all(|family| {
        s.families
            .iter()
            .any(|f| f.family == *family && f.telemetry.recorder_available)
    });
    let rpi = match pipeline.rpi_supervisor.try_snapshot() {
        RpiDepthStateCacheRead::Ready(Some(s)) => s.recorder_pressure.is_some_and(|p| p.available),
        _ => false,
    };
    ordinary && rpi
}
