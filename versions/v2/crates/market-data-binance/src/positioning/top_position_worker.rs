//! Optional F3 source; credentials are injected separately from Settings.
use super::TopTraderPositionRequestCustody;
use super::{MarketDataCredential, TopTraderPositionRatioRequest, TopTraderPositionRatioResponse};
use crate::SourceProvenanceAuthority;
use crate::sampled_worker::{
    SAMPLE_QUEUE_CAPACITY, SampledWorkerHandle, SampledWorkerPolicy, SampledWorkerStatus,
    SampledWorkerStatusSeed, start_sampled_worker,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use v2_runtime_core::DurationMicros;

#[path = "top_position_endpoint.rs"]
mod endpoint;
use endpoint::Endpoint;
const ENDPOINT: &str = "https://fapi.binance.com/futures/data/topLongShortPositionRatio";

/// External adapter DTO; internal consumers keep the complete Settings Arc.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopTraderPositionRatioSamplerConfig {
    pub request: TopTraderPositionRatioRequest,
    pub poll_interval_us: DurationMicros,
    pub recovery_backoff_us: DurationMicros,
}
impl TopTraderPositionRatioSamplerConfig {
    /// Refuses invalid identity/access seeds and noncanonical source cadence.
    pub fn validate(&self) -> Result<(), String> {
        if self.request.market_family != crate::FuturesMarketFamily::UsdM
            || self.request.period_us != super::TOP_TRADER_POSITION_PERIOD_US
            || self.request.source_revision == 0
            || self.request.sampler_generation == 0
            || self.request.request_sequence != 0
            || self.request.access != super::TopTraderPositionAccess::Missing
            || !(super::TOP_TRADER_POSITION_PERIOD_US..=86_400_000_000)
                .contains(&self.poll_interval_us)
            || self.recovery_backoff_us == 0
        {
            return Err("invalid top-position sampler configuration".into());
        }
        Ok(())
    }
}
/// Owns a source generation and one immutable process-only credential handle.
pub struct TopTraderPositionRatioSampler {
    inner: SampledWorkerHandle<TopTraderPositionRatioResponse>,
    provenance: SourceProvenanceAuthority,
    custody: Option<Arc<dyn TopTraderPositionRequestCustody>>,
    credential: MarketDataCredential,
    rejected: Arc<AtomicBool>,
    first_shutdown: Option<Result<(), String>>,
}
impl TopTraderPositionRatioSampler {
    /// Missing credentials refuse before thread creation, binding or network I/O.
    pub fn start(
        config: TopTraderPositionRatioSamplerConfig,
        credential: Option<MarketDataCredential>,
    ) -> Result<Self, String> {
        Self::start_configured(config, credential, ENDPOINT, None)
    }
    /// Starts with bounded original-request custody and coherent bound provenance.
    pub fn start_with_custody(
        config: TopTraderPositionRatioSamplerConfig,
        credential: Option<MarketDataCredential>,
        custody: Arc<dyn TopTraderPositionRequestCustody>,
    ) -> Result<Self, String> {
        Self::start_configured(config, credential, ENDPOINT, Some(custody))
    }
    fn start_configured(
        config: TopTraderPositionRatioSamplerConfig,
        credential: Option<MarketDataCredential>,
        endpoint: &str,
        custody: Option<Arc<dyn TopTraderPositionRequestCustody>>,
    ) -> Result<Self, String> {
        config.validate()?;
        let credential = credential.ok_or("top-position credential unavailable")?;
        let policy = SampledWorkerPolicy::new(
            "top-trader-position-ratio",
            Duration::from_micros(config.poll_interval_us),
            Duration::from_micros(config.recovery_backoff_us),
        )?;
        let provenance = SourceProvenanceAuthority::new(
            config.request.source_revision,
            config.request.source_fingerprint,
        );
        let seed = SampledWorkerStatusSeed::from_provenance(
            provenance.load(),
            config.request.sampler_generation,
        );
        let rejected = Arc::new(AtomicBool::new(false));
        let source = Endpoint {
            url: format!(
                "{endpoint}?symbol={}&period=5m&limit=1",
                config.request.symbol.as_str()
            ),
            request: config.request,
            provenance: provenance.clone(),
            custody: custody.clone(),
            credential: credential.clone(),
            rejected: rejected.clone(),
        };
        Ok(Self {
            inner: start_sampled_worker(source, policy, seed)?,
            provenance,
            custody,
            credential,
            rejected,
            first_shutdown: None,
        })
    }
    /// Try-only queue read, without network I/O or waiting for queue accounting.
    pub fn poll(&self) -> Result<Option<TopTraderPositionRatioResponse>, String> {
        self.inner.try_recv()
    }
    /// Reads telemetry only on the off-path source lifecycle lane.
    pub fn status(&self) -> SampledWorkerStatus {
        self.inner.status()
    }
    /// Process-only access metadata; never reveals credential material.
    pub fn access(&self) -> super::TopTraderPositionAccess {
        if self.rejected.load(Ordering::Acquire) {
            super::TopTraderPositionAccess::Rejected
        } else {
            super::TopTraderPositionAccess::Ready {
                rotation_generation: self.credential.rotation_generation(),
            }
        }
    }
    /// Changes future request provenance only; custodied sources own their binding.
    pub fn update_provenance(&self, revision: u64, fingerprint: u64) -> Result<(), String> {
        if revision == 0 || self.custody.is_some() {
            return Err("invalid top-position provenance".into());
        }
        self.provenance.update(revision, fingerprint);
        Ok(())
    }
    /// Cancels and actually joins before draining refusals and retiring custody.
    pub fn shutdown(&mut self) -> Result<(), String> {
        if let Some(result) = &self.first_shutdown {
            return result.clone();
        }
        let result = self.inner.shutdown();
        if let Some(custody) = &self.custody {
            for _ in 0..SAMPLE_QUEUE_CAPACITY {
                match self.inner.try_recv() {
                    Ok(Some(output)) => custody.output_refused(
                        output,
                        super::TopTraderPositionOutputRefusal::ShutdownRetired,
                    ),
                    _ => break,
                }
            }
            custody.retire();
        }
        self.first_shutdown = Some(result.clone());
        result
    }
}
impl Drop for TopTraderPositionRatioSampler {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
#[cfg(test)]
#[path = "top_position_worker_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "top_position_fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "top_position_native_spec.rs"]
mod native_spec;
