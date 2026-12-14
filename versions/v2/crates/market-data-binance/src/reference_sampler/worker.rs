use std::time::Duration;

use crate::SourceProvenanceAuthority;
use crate::sampled_worker::{
    SampledEndpoint, SampledHttpRequest, SampledHttpResponse, SampledWorkerHandle,
    SampledWorkerPolicy, SampledWorkerStatus, SampledWorkerStatusSeed, start_sampled_worker,
};

use super::{
    FundingPolicyDisposition, FundingPolicyRequest, ProviderBasisRequest, ProviderBasisResponse,
    parse_funding_policy_response, parse_provider_basis_response,
};

/// Complete external request projection for the funding-policy sampler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FundingPolicySamplerConfig {
    pub endpoint: String,
    pub request: FundingPolicyRequest,
    pub poll_interval: Duration,
    pub recovery_backoff: Duration,
}

impl FundingPolicySamplerConfig {
    /// Rejects empty identity and zero timing values before any worker starts.
    pub fn validate(&self) -> Result<(), String> {
        if self.endpoint.trim().is_empty()
            || self.request.symbol.trim().is_empty()
            || self.poll_interval.is_zero()
            || self.recovery_backoff.is_zero()
        {
            return Err("invalid funding-policy sampler configuration".to_owned());
        }
        Ok(())
    }
}

/// Non-blocking handle for one independent funding-policy family worker.
pub struct FundingPolicySampler {
    inner: SampledWorkerHandle<FundingPolicyDisposition>,
    provenance: SourceProvenanceAuthority,
}

/// Complete external request projection for the provider-basis sampler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderBasisSamplerConfig {
    pub endpoint: String,
    pub request: ProviderBasisRequest,
    pub poll_interval: Duration,
    pub recovery_backoff: Duration,
}

impl ProviderBasisSamplerConfig {
    /// Rejects empty identity and zero timing values before any worker starts.
    pub fn validate(&self) -> Result<(), String> {
        if self.endpoint.trim().is_empty()
            || self.request.pair.trim().is_empty()
            || self.poll_interval.is_zero()
            || self.recovery_backoff.is_zero()
        {
            return Err("invalid provider-basis sampler configuration".to_owned());
        }
        Ok(())
    }
}

/// Non-blocking handle for one independent provider-basis family worker.
pub struct ProviderBasisSampler {
    inner: SampledWorkerHandle<ProviderBasisResponse>,
    provenance: SourceProvenanceAuthority,
}

impl ProviderBasisSampler {
    /// Starts one bounded provider-basis worker with its configured Settings identity.
    pub fn start(config: ProviderBasisSamplerConfig) -> Result<Self, String> {
        let provenance = SourceProvenanceAuthority::new(
            config.request.source_revision,
            config.request.source_fingerprint,
        );
        Self::start_with_provenance_authority(config, provenance)
    }

    /// Starts with a shared coherent Settings identity authority.
    pub fn start_with_provenance_authority(
        config: ProviderBasisSamplerConfig,
        provenance: SourceProvenanceAuthority,
    ) -> Result<Self, String> {
        config.validate()?;
        let policy = SampledWorkerPolicy::new(
            "provider-basis",
            config.poll_interval,
            config.recovery_backoff,
        )?;
        let endpoint = ProviderBasisEndpoint {
            url: config.endpoint,
            request: config.request,
            provenance: provenance.clone(),
        };
        let status_seed = SampledWorkerStatusSeed::from_provenance(
            endpoint.provenance.load(),
            endpoint.request.sampler_generation,
        );
        Ok(Self {
            inner: start_sampled_worker(endpoint, policy, status_seed)?,
            provenance,
        })
    }

    /// Receives one completed sample without waiting for network or parser work.
    pub fn poll(&self) -> Result<Option<ProviderBasisResponse>, String> {
        self.inner.try_recv()
    }

    #[must_use]
    /// Returns the latest bounded worker telemetry snapshot.
    pub fn status(&self) -> SampledWorkerStatus {
        self.inner.status()
    }

    /// Cancels and joins the family worker inside the fixed shutdown budget.
    pub fn shutdown(&mut self) -> Result<(), String> {
        self.inner.shutdown()
    }

    /// Rotates the Settings identity used by the next request without restarting.
    pub fn update_provenance(&self, source_revision: u64, source_fingerprint: u64) {
        self.provenance.update(source_revision, source_fingerprint);
    }
}

impl FundingPolicySampler {
    /// Starts a current-thread Tokio worker outside the caller's runtime.
    pub fn start(config: FundingPolicySamplerConfig) -> Result<Self, String> {
        let provenance = SourceProvenanceAuthority::new(
            config.request.source_revision,
            config.request.source_fingerprint,
        );
        Self::start_with_provenance_authority(config, provenance)
    }

    /// Starts with a shared coherent Settings identity authority.
    pub fn start_with_provenance_authority(
        config: FundingPolicySamplerConfig,
        provenance: SourceProvenanceAuthority,
    ) -> Result<Self, String> {
        config.validate()?;
        let policy = SampledWorkerPolicy::new(
            "funding-policy",
            config.poll_interval,
            config.recovery_backoff,
        )?;
        let endpoint = FundingPolicyEndpoint {
            url: config.endpoint,
            request: config.request,
            provenance: provenance.clone(),
        };
        let status_seed = SampledWorkerStatusSeed::from_provenance(
            endpoint.provenance.load(),
            endpoint.request.sampler_generation,
        );
        Ok(Self {
            inner: start_sampled_worker(endpoint, policy, status_seed)?,
            provenance,
        })
    }

    /// Receives one sample without waiting for network or parser work.
    pub fn poll(&self) -> Result<Option<FundingPolicyDisposition>, String> {
        self.inner.try_recv()
    }

    #[must_use]
    /// Returns the latest bounded worker telemetry snapshot.
    pub fn status(&self) -> SampledWorkerStatus {
        self.inner.status()
    }

    /// Cancels and joins the family worker inside its fixed shutdown budget.
    pub fn shutdown(&mut self) -> Result<(), String> {
        self.inner.shutdown()
    }

    /// Rotates the Settings identity used by the next request without restarting.
    pub fn update_provenance(&self, source_revision: u64, source_fingerprint: u64) {
        self.provenance.update(source_revision, source_fingerprint);
    }
}

struct FundingPolicyEndpoint {
    url: String,
    request: FundingPolicyRequest,
    provenance: SourceProvenanceAuthority,
}

impl SampledEndpoint for FundingPolicyEndpoint {
    type Request = FundingPolicyRequest;
    type Output = FundingPolicyDisposition;

    fn public_request_timeout(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn request(
        &mut self,
        request_sequence: u64,
    ) -> Result<(Self::Request, SampledHttpRequest), String> {
        let provenance = self.provenance.load();
        let mut typed = self.request.clone();
        typed.request_sequence = request_sequence;
        typed.source_revision = provenance.source_revision;
        typed.source_fingerprint = provenance.source_fingerprint;
        let sampler_generation = typed.sampler_generation;
        Ok((
            typed,
            SampledHttpRequest {
                url: self.url.clone(),
                source_revision: provenance.source_revision,
                source_fingerprint: provenance.source_fingerprint,
                sampler_generation,
                request_sequence,
                provider_weight: 0,
            },
        ))
    }

    fn parse(
        &mut self,
        request: Self::Request,
        response: SampledHttpResponse,
    ) -> Result<Self::Output, String> {
        if response.source_revision != request.source_revision
            || response.source_fingerprint != request.source_fingerprint
            || response.sampler_generation != request.sampler_generation
            || response.request_sequence != request.request_sequence
        {
            return Err("funding-policy response provenance mismatch".to_owned());
        }
        let body = std::str::from_utf8(&response.body)
            .map_err(|error| format!("funding-policy response is not UTF-8: {error}"))?;
        parse_funding_policy_response(
            body,
            &request,
            response.request_started_us,
            response.received_at_us,
        )
    }
}

struct ProviderBasisEndpoint {
    url: String,
    request: ProviderBasisRequest,
    provenance: SourceProvenanceAuthority,
}

impl SampledEndpoint for ProviderBasisEndpoint {
    type Request = ProviderBasisRequest;
    type Output = ProviderBasisResponse;

    fn request(
        &mut self,
        request_sequence: u64,
    ) -> Result<(Self::Request, SampledHttpRequest), String> {
        let provenance = self.provenance.load();
        let mut typed = self.request.clone();
        typed.request_sequence = request_sequence;
        typed.source_revision = provenance.source_revision;
        typed.source_fingerprint = provenance.source_fingerprint;
        let sampler_generation = typed.sampler_generation;
        Ok((
            typed,
            SampledHttpRequest {
                url: self.url.clone(),
                source_revision: provenance.source_revision,
                source_fingerprint: provenance.source_fingerprint,
                sampler_generation,
                request_sequence,
                provider_weight: 0,
            },
        ))
    }

    fn parse(
        &mut self,
        request: Self::Request,
        response: SampledHttpResponse,
    ) -> Result<Self::Output, String> {
        if response.source_revision != request.source_revision
            || response.source_fingerprint != request.source_fingerprint
            || response.sampler_generation != request.sampler_generation
            || response.request_sequence != request.request_sequence
        {
            return Err("provider-basis response provenance mismatch".to_owned());
        }
        let body = std::str::from_utf8(&response.body)
            .map_err(|error| format!("provider-basis response is not UTF-8: {error}"))?;
        parse_provider_basis_response(
            body,
            &request,
            response.request_started_us,
            response.received_at_us,
        )
    }
}
