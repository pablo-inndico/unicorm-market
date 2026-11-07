use super::{
    GLOBAL_ACCOUNT_PERIOD_US, GlobalAccountRatioRequest, GlobalAccountRatioResponse,
    parse_global_account_ratio_response,
};
use super::{GlobalAccountOutputRefusal, GlobalAccountRequestCustody, GlobalAccountRequestFailure};
use crate::sampled_worker::{
    SampledEndpoint, SampledFailureKind, SampledHttpRequest, SampledHttpResponse,
    SampledOutputRefusal, SampledWorkerHandle, SampledWorkerPolicy, SampledWorkerStatusSeed,
    start_sampled_worker,
};
use crate::{SampledWorkerStatus, SourceProvenanceAuthority};
use std::{sync::Arc, time::Duration};
use v2_runtime_core::DurationMicros;

#[path = "global_admission.rs"]
mod admission;

const ENDPOINT: &str = "https://fapi.binance.com/futures/data/globalLongShortAccountRatio";

#[cfg(test)]
#[path = "global_admission_spec.rs"]
mod admission_spec;

/// External adapter projection; internal owners still retain full Settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalAccountRatioSamplerConfig {
    pub request: GlobalAccountRatioRequest,
    pub poll_interval_us: DurationMicros,
    pub recovery_backoff_us: DurationMicros,
}

impl GlobalAccountRatioSamplerConfig {
    /// Validates identity, source cadence and canonical timing before startup.
    pub fn validate(&self) -> Result<(), String> {
        if self.request.market_family != crate::FuturesMarketFamily::UsdM
            || self.request.period_us != GLOBAL_ACCOUNT_PERIOD_US
            || self.request.source_revision == 0
            || self.request.sampler_generation == 0
            || self.request.request_sequence != 0
            || !(GLOBAL_ACCOUNT_PERIOD_US..=86_400_000_000).contains(&self.poll_interval_us)
            || self.recovery_backoff_us == 0
        {
            return Err("invalid global-account sampler configuration".to_owned());
        }
        Ok(())
    }
}

/// Source-lifecycle handle; poll/status/shutdown never run on canonical paths.
pub struct GlobalAccountRatioSampler {
    inner: SampledWorkerHandle<GlobalAccountRatioResponse>,
    provenance: SourceProvenanceAuthority,
    custody: Option<Arc<dyn GlobalAccountRequestCustody>>,
    first_shutdown: Option<Result<(), String>>,
}

impl GlobalAccountRatioSampler {
    /// Starts the public latest-five-minute source; no history or credentials.
    pub fn start(config: GlobalAccountRatioSamplerConfig) -> Result<Self, String> {
        Self::start_target(config, ENDPOINT, |_| {})
    }

    /// Starts with a single original-request custody authority before any I/O.
    pub fn start_with_custody(
        config: GlobalAccountRatioSamplerConfig,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Self, String> {
        Self::start_custodied_target(config, ENDPOINT, custody)
    }

    fn start_custodied_target(
        config: GlobalAccountRatioSamplerConfig,
        endpoint: &str,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Self, String> {
        Self::start_configured(config, endpoint, |_| {}, Some(custody))
    }

    fn start_target(
        config: GlobalAccountRatioSamplerConfig,
        endpoint: &str,
        observe_policy: impl FnOnce(&SampledWorkerPolicy),
    ) -> Result<Self, String> {
        Self::start_configured(config, endpoint, observe_policy, None)
    }

    fn start_configured(
        config: GlobalAccountRatioSamplerConfig,
        endpoint: &str,
        observe_policy: impl FnOnce(&SampledWorkerPolicy),
        custody: Option<Arc<dyn GlobalAccountRequestCustody>>,
    ) -> Result<Self, String> {
        config.validate()?;
        let policy = SampledWorkerPolicy::new(
            "global-account-ratio",
            Duration::from_micros(config.poll_interval_us),
            Duration::from_micros(config.recovery_backoff_us),
        )?;
        observe_policy(&policy);
        let provenance = SourceProvenanceAuthority::new(
            config.request.source_revision,
            config.request.source_fingerprint,
        );
        let status_seed = SampledWorkerStatusSeed::from_provenance(
            provenance.load(),
            config.request.sampler_generation,
        );
        let endpoint = Endpoint {
            url: format!(
                "{endpoint}?symbol={}&period=5m&limit=1",
                config.request.symbol.as_str()
            ),
            request: config.request,
            provenance: provenance.clone(),
            custody: custody.clone(),
        };
        Ok(Self {
            inner: start_sampled_worker(endpoint, policy, status_seed)?,
            provenance,
            custody,
            first_shutdown: None,
        })
    }

    /// Reads one result without network I/O or waiting for queue accounting.
    /// None includes temporary accounting contention, not only an empty queue.
    pub fn poll(&self) -> Result<Option<GlobalAccountRatioResponse>, String> {
        self.inner.try_recv()
    }

    /// Copies adapter telemetry on its off-path source lifecycle lane.
    pub fn status(&self) -> SampledWorkerStatus {
        self.inner.status()
    }

    /// Updates future request provenance without restamping in-flight results.
    pub fn update_provenance(&self, revision: u64, fingerprint: u64) -> Result<(), String> {
        if revision == 0 || self.custody.is_some() {
            return Err("invalid global-account provenance".to_owned());
        }
        self.provenance.update(revision, fingerprint);
        Ok(())
    }

    /// Cancels and actually joins through the unchanged sampled-worker contract.
    pub fn shutdown(&mut self) -> Result<(), String> {
        let Some(custody) = &self.custody else {
            return self.inner.shutdown();
        };
        if let Some(result) = &self.first_shutdown {
            return result.clone();
        }
        let result = self.inner.shutdown();
        for _ in 0..crate::sampled_worker::SAMPLE_QUEUE_CAPACITY {
            match self.inner.try_recv() {
                Ok(Some(output)) => {
                    custody.output_refused(output, GlobalAccountOutputRefusal::ShutdownRetired)
                }
                _ => break,
            }
        }
        custody.retire();
        self.first_shutdown = Some(result.clone());
        result
    }
}
impl Drop for GlobalAccountRatioSampler {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

struct Endpoint {
    url: String,
    request: GlobalAccountRatioRequest,
    provenance: SourceProvenanceAuthority,
    custody: Option<Arc<dyn GlobalAccountRequestCustody>>,
}

impl SampledEndpoint for Endpoint {
    type Request = GlobalAccountRatioRequest;
    type Output = GlobalAccountRatioResponse;

    fn request(&mut self, sequence: u64) -> Result<(Self::Request, SampledHttpRequest), String> {
        match self.prepare_admission(sequence)? {
            crate::sampled_worker::RequestAttempt::Ready(typed, request) => Ok((typed, request)),
            crate::sampled_worker::RequestAttempt::Deferred => {
                Err("global-account request admission deferred".into())
            }
        }
    }
    fn request_attempt(
        &mut self,
        sequence: u64,
    ) -> Result<crate::sampled_worker::RequestAttempt<Self::Request>, String> {
        self.prepare_admission(sequence)
    }

    fn parse(
        &mut self,
        request: Self::Request,
        response: SampledHttpResponse,
    ) -> Result<Self::Output, String> {
        let result = (|| {
            if response.source_revision != request.source_revision
                || response.source_fingerprint != request.source_fingerprint
                || response.sampler_generation != request.sampler_generation
                || response.request_sequence != request.request_sequence
            {
                return Err("global-account response provenance mismatch".to_owned());
            }
            let body = std::str::from_utf8(&response.body)
                .map_err(|_| "global-account response is not UTF-8".to_owned())?;
            parse_global_account_ratio_response(
                body,
                &request,
                response.request_started_us,
                response.received_at_us,
            )
            .map_err(|error| error.to_string())
        })();
        if result.is_err() {
            if let Some(custody) = &self.custody {
                custody.request_failed(request, GlobalAccountRequestFailure::Parse);
            }
        }
        result
    }
    fn output_refused(&mut self, output: &Self::Output, reason: SampledOutputRefusal) {
        if let Some(custody) = &self.custody {
            let reason = match reason {
                SampledOutputRefusal::Full => GlobalAccountOutputRefusal::Full,
                SampledOutputRefusal::Disconnected => GlobalAccountOutputRefusal::Disconnected,
                SampledOutputRefusal::AccountingUnavailable => {
                    GlobalAccountOutputRefusal::AccountingUnavailable
                }
            };
            custody.output_refused(*output, reason);
        }
    }
    fn request_failed(&mut self, request: &Self::Request, reason: SampledFailureKind) {
        if let Some(custody) = &self.custody {
            let reason = match reason {
                SampledFailureKind::Cancelled => GlobalAccountRequestFailure::Cancelled,
                SampledFailureKind::Timeout => GlobalAccountRequestFailure::Timeout,
                SampledFailureKind::Dns => GlobalAccountRequestFailure::Dns,
                SampledFailureKind::Transport => GlobalAccountRequestFailure::Transport,
                SampledFailureKind::Protocol => GlobalAccountRequestFailure::Protocol,
                SampledFailureKind::RateLimited => GlobalAccountRequestFailure::RateLimited,
                SampledFailureKind::Oversized => GlobalAccountRequestFailure::Oversized,
            };
            custody.request_failed(*request, reason);
        }
    }
}

#[cfg(test)]
#[path = "global_worker_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "global_custody_spec.rs"]
mod custody_spec;

#[cfg(test)]
#[path = "global_worker_fixture.rs"]
mod fixture;
