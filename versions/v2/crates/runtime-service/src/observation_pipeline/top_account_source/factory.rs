//! F2-only sampler port and external DTO boundary. No reduced internal Settings.
use super::*;
use v2_market_data_binance::{
    SampledWorkerStatus,
    positioning::{TopTraderAccountRatioSampler, TopTraderAccountRatioSamplerConfig},
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) enum StartFailure {
    MissingCredential,
    StartFailed,
}
pub(in crate::observation_pipeline) trait TopSampler: Send {
    fn poll(&mut self) -> Result<Option<Response>, ()>;
    fn status(&self) -> SampledWorkerStatus;
    fn shutdown(&mut self) -> Result<(), ()>;
}
pub(in crate::observation_pipeline) trait TopSamplerFactory:
    Send + Sync + 'static
{
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn TopTraderAccountRequestCustody>,
    ) -> Result<Box<dyn TopSampler>, StartFailure>;
}
#[derive(Default)]
pub(in crate::observation_pipeline) struct BinanceTopFactory {
    pub(in crate::observation_pipeline) credential:
        Option<v2_market_data_binance::positioning::MarketDataCredential>,
}
impl TopSamplerFactory for BinanceTopFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn TopTraderAccountRequestCustody>,
    ) -> Result<Box<dyn TopSampler>, StartFailure> {
        if self.credential.is_none() {
            return Err(StartFailure::MissingCredential);
        }
        let config = configuration(settings, generation)?;
        TopTraderAccountRatioSampler::start_with_custody(config, self.credential.clone(), custody)
            .map(|s| Box::new(s) as Box<dyn TopSampler>)
            .map_err(|_| StartFailure::StartFailed)
    }
}
impl TopSampler for TopTraderAccountRatioSampler {
    fn poll(&mut self) -> Result<Option<Response>, ()> {
        TopTraderAccountRatioSampler::poll(self).map_err(|_| ())
    }
    fn status(&self) -> SampledWorkerStatus {
        TopTraderAccountRatioSampler::status(self)
    }
    fn shutdown(&mut self) -> Result<(), ()> {
        TopTraderAccountRatioSampler::shutdown(self).map_err(|_| ())
    }
}
/// The proven external sampled shell has a fixed32-item output queue.
pub(super) const OUTPUT_CAPACITY: usize = 32;
pub(super) fn configuration(
    settings: &SharedSettingsSnapshot,
    generation: u64,
) -> Result<TopTraderAccountRatioSamplerConfig, StartFailure> {
    super::supported(settings).map_err(|_| StartFailure::StartFailed)?;
    if generation == 0 {
        return Err(StartFailure::StartFailed);
    }
    let c = settings.candidate();
    let config = TopTraderAccountRatioSamplerConfig {
        request: Request {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new(c.pair().as_str())
                .map_err(|_| StartFailure::StartFailed)?,
            period_us: TOP_TRADER_ACCOUNT_PERIOD_US,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: generation,
            request_sequence: 0,
            access: v2_market_data_binance::positioning::TopTraderAccountAccess::Missing,
        },
        poll_interval_us: c.observation_policy.top_trader_account_ratio_poll_us,
        recovery_backoff_us: c.recovery_backoff_us,
    };
    config.validate().map_err(|_| StartFailure::StartFailed)?;
    Ok(config)
}

/// The external port admits requests only against the original live I/O epoch.
pub(super) struct CaptureCustody {
    pub(super) inner: Arc<TopAccountCustody>,
    pub(super) authority: Arc<super::control::CaptureAuthority>,
    pub(super) epoch: u64,
    pub(super) gate: super::super::ingress::gate::PublicationGate,
}
impl TopTraderAccountRequestCustody for CaptureCustody {
    fn try_bind(
        &self,
        request: Request,
    ) -> Result<v2_market_data_binance::positioning::TopTraderAccountRequestAdmission, Error> {
        let _lease = self.gate.try_enter().ok_or(Error::Unavailable)?;
        if !self.authority.allows_io(self.epoch) {
            return Err(Error::Unavailable);
        }
        self.inner.try_bind(request)
    }
    fn output_refused(&self, r: Response, cause: TopTraderAccountOutputRefusal) {
        self.inner.output_refused(r, cause);
    }
    fn request_failed(&self, r: Request, cause: TopTraderAccountRequestFailure) {
        self.inner.request_failed(r, cause);
    }
    fn retire(&self) {
        self.inner.retire();
    }
}
