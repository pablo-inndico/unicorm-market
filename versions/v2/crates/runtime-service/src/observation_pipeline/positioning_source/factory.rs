//! F1-only sampler port and external DTO boundary. No reduced internal Settings.
use super::*;
use v2_market_data_binance::{
    SampledWorkerStatus,
    positioning::{GlobalAccountRatioSampler, GlobalAccountRatioSamplerConfig},
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct StartFailure;
pub(in crate::observation_pipeline) trait GlobalSampler:
    Send
{
    fn poll(&mut self) -> Result<Option<Response>, ()>;
    fn status(&self) -> SampledWorkerStatus;
    fn shutdown(&mut self) -> Result<(), ()>;
}
pub(in crate::observation_pipeline) trait GlobalSamplerFactory:
    Send + Sync + 'static
{
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure>;
}
pub(in crate::observation_pipeline) struct BinanceGlobalFactory;
impl GlobalSamplerFactory for BinanceGlobalFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        let config = configuration(settings, generation)?;
        GlobalAccountRatioSampler::start_with_custody(config, custody)
            .map(|s| Box::new(s) as Box<dyn GlobalSampler>)
            .map_err(|_| StartFailure)
    }
}
impl GlobalSampler for GlobalAccountRatioSampler {
    fn poll(&mut self) -> Result<Option<Response>, ()> {
        GlobalAccountRatioSampler::poll(self).map_err(|_| ())
    }
    fn status(&self) -> SampledWorkerStatus {
        GlobalAccountRatioSampler::status(self)
    }
    fn shutdown(&mut self) -> Result<(), ()> {
        GlobalAccountRatioSampler::shutdown(self).map_err(|_| ())
    }
}
/// The proven external sampled shell has a fixed32-item output queue.
pub(super) const OUTPUT_CAPACITY: usize = 32;
pub(super) fn configuration(
    settings: &SharedSettingsSnapshot,
    generation: u64,
) -> Result<GlobalAccountRatioSamplerConfig, StartFailure> {
    super::supported(settings).map_err(|_| StartFailure)?;
    if generation == 0 {
        return Err(StartFailure);
    }
    let c = settings.candidate();
    let config = GlobalAccountRatioSamplerConfig {
        request: Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(c.pair().as_str()).map_err(|_| StartFailure)?,
            period_us: GLOBAL_ACCOUNT_PERIOD_US,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: generation,
            request_sequence: 0,
        },
        poll_interval_us: c.observation_policy.global_account_ratio_poll_us,
        recovery_backoff_us: c.recovery_backoff_us,
    };
    config.validate().map_err(|_| StartFailure)?;
    Ok(config)
}

/// The external port admits requests only against the original live I/O epoch.
pub(super) struct CaptureCustody {
    pub(super) inner: Arc<PositioningCustody>,
    pub(super) authority: Arc<super::control::CaptureAuthority>,
    pub(super) epoch: u64,
    pub(super) gate: super::super::ingress::gate::PublicationGate,
}
impl GlobalAccountRequestCustody for CaptureCustody {
    fn bind(&self, request: Request) -> Result<SourceProvenance, Error> {
        let _lease = self.gate.try_enter().ok_or(Error::Unavailable)?;
        if !self.authority.allows_io(self.epoch) {
            return Err(Error::Unavailable);
        }
        self.inner.bind(request)
    }
    fn try_bind(
        &self,
        request: Request,
    ) -> Result<v2_market_data_binance::positioning::GlobalAccountRequestAdmission, Error> {
        let _lease = self.gate.try_enter().ok_or(Error::Unavailable)?;
        if !self.authority.allows_io(self.epoch) {
            return Err(Error::Unavailable);
        }
        self.inner.try_bind(request)
    }
    fn output_refused(&self, r: Response, cause: GlobalAccountOutputRefusal) {
        self.inner.output_refused(r, cause);
    }
    fn request_failed(&self, r: Request, cause: GlobalAccountRequestFailure) {
        self.inner.request_failed(r, cause);
    }
    fn retire(&self) {
        self.inner.retire();
    }
}
