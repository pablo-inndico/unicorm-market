use std::time::Duration;

use v2_market_data_binance::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig, ProviderBasisRequest, ProviderBasisResponse, ProviderBasisSampler,
    ProviderBasisSamplerConfig,
};
use v2_market_observation::{
    BasisContractType, DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderBasisPeriod,
    ProviderBasisRecordKind, ProviderSampleIdentity, SampledSourceReason, SampledSourceState,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

use self::{
    plan::{ReferenceFamily, ReferencePlan},
    quality::{quality_observation, quality_value, reference_status},
    supervisor::{ReferenceSampler, ReferenceSamplerFactory, ReferenceSamplerStatus},
};

pub(super) mod plan;
mod quality;
pub(super) mod supervisor;

const FUNDING_POLICY_ENDPOINT: &str = "https://fapi.binance.com/fapi/v1/fundingInfo";
const BASIS_ENDPOINT: &str = "https://fapi.binance.com/futures/data/basis";

pub(super) struct BinanceReferenceSamplerFactory;

impl ReferenceSamplerFactory for BinanceReferenceSamplerFactory {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        source_generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        match family {
            ReferenceFamily::FundingPolicy => Ok(Box::new(FundingSampler(funding_sampler(
                &plan.settings,
                source_generation,
            )?))),
            ReferenceFamily::ProviderBasis => Ok(Box::new(BasisSampler(basis_sampler(
                &plan.settings,
                source_generation,
            )?))),
        }
    }
}

struct FundingSampler(FundingPolicySampler);

impl ReferenceSampler for FundingSampler {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.0.update_provenance(revision, fingerprint);
    }

    fn poll(&mut self) -> Result<Option<v2_market_observation::TypedObservation>, String> {
        self.0
            .poll()
            .map(|value| value.and_then(funding_observation))
    }

    fn status(&self) -> Option<ReferenceSamplerStatus> {
        Some(reference_status(self.0.status()))
    }

    fn shutdown(&mut self) -> Result<(), String> {
        self.0.shutdown()
    }
}

struct BasisSampler(ProviderBasisSampler);

impl ReferenceSampler for BasisSampler {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.0.update_provenance(revision, fingerprint);
    }

    fn poll(&mut self) -> Result<Option<v2_market_observation::TypedObservation>, String> {
        self.0.poll().map(|value| value.and_then(basis_observation))
    }

    fn status(&self) -> Option<ReferenceSamplerStatus> {
        Some(reference_status(self.0.status()))
    }

    fn shutdown(&mut self) -> Result<(), String> {
        self.0.shutdown()
    }
}

fn funding_sampler(
    settings: &SharedSettingsSnapshot,
    source_generation: u64,
) -> Result<FundingPolicySampler, String> {
    let policy = &settings.candidate().observation_policy;
    FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: FUNDING_POLICY_ENDPOINT.to_owned(),
        request: FundingPolicyRequest {
            symbol: settings.pair().as_str().to_owned(),
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: source_generation,
            request_sequence: 0,
        },
        poll_interval: Duration::from_micros(policy.funding_policy_poll_us),
        recovery_backoff: Duration::from_micros(settings.candidate().recovery_backoff_us),
    })
}

fn basis_sampler(
    settings: &SharedSettingsSnapshot,
    source_generation: u64,
) -> Result<ProviderBasisSampler, String> {
    let policy = &settings.candidate().observation_policy;
    let pair = settings.pair().as_str();
    ProviderBasisSampler::start(ProviderBasisSamplerConfig {
        endpoint: format!("{BASIS_ENDPOINT}?pair={pair}&contractType=PERPETUAL&period=5m&limit=1"),
        request: ProviderBasisRequest {
            pair: pair.to_owned(),
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: source_generation,
            request_sequence: 0,
        },
        poll_interval: Duration::from_micros(policy.provider_basis_poll_us),
        recovery_backoff: Duration::from_micros(settings.candidate().recovery_backoff_us),
    })
}

pub(super) fn funding_observation(
    disposition: FundingPolicyDisposition,
) -> Option<v2_market_observation::TypedObservation> {
    let sample = match disposition {
        FundingPolicyDisposition::Reported(sample) => sample,
        FundingPolicyDisposition::NotReported {
            symbol,
            received_at_us,
            source_revision,
            source_fingerprint,
            sampler_generation,
            request_sequence,
            ..
        } => {
            return quality_value(
                &symbol,
                ObservationFamily::FundingPolicy,
                ReferenceSamplerStatus {
                    state: SampledSourceState::Unavailable,
                    reason: SampledSourceReason::ProviderNotReported,
                    source_revision,
                    source_fingerprint,
                    sampler_generation,
                    request_sequence,
                    requests: request_sequence,
                    provider_weight: 0,
                    rate_limits: 0,
                    queue_depth: 0,
                    queue_high_water: 0,
                    dropped_outputs: 0,
                    backoff_us: 0,
                },
                received_at_us,
            );
        }
    };
    let identity = identity(
        &sample.symbol,
        SourceRoute::FundingPolicy,
        sample.sampler_generation,
        sample.request_sequence,
        sample.request_started_us,
        sample.received_at_us,
        sample.source_revision,
        sample.source_fingerprint,
    )?;
    Some(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::FundingPolicy,
            identity,
            [],
        ),
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap: sample.adjusted_rate_cap,
            adjusted_rate_floor: sample.adjusted_rate_floor,
            funding_interval_hours: sample.funding_interval_hours,
        },
    ))
}

pub(super) fn basis_observation(
    sample: ProviderBasisResponse,
) -> Option<v2_market_observation::TypedObservation> {
    let identity = identity(
        &sample.pair,
        SourceRoute::ProviderBasis,
        sample.sampler_generation,
        sample.request_sequence,
        sample.period_start_us,
        sample.received_at_us,
        sample.source_revision,
        sample.source_fingerprint,
    )?;
    Some(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ProviderBasis,
            identity,
            [],
        ),
        ObservationPayload::ProviderBasis {
            contract_type: BasisContractType::Perpetual,
            period: ProviderBasisPeriod::FiveMinutes,
            period_start_us: sample.period_start_us,
            index_price: sample.index_price,
            futures_price: sample.futures_price,
            absolute_basis: sample.absolute_basis,
            basis_rate: sample.basis_rate,
            annualized_basis_rate: sample.annualized_basis_rate,
            provider_period_revision: None,
            record_kind: ProviderBasisRecordKind::OutsideRetentionAudit,
            is_new_value: false,
            closed_at_confirmation: false,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn identity(
    pair: &str,
    route: SourceRoute,
    generation: u64,
    sequence: u64,
    event_time_us: u64,
    receive_time_us: u64,
    revision: u64,
    fingerprint: u64,
) -> Option<ProviderSampleIdentity> {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(pair).ok()?,
        route,
        IdentityProvenance::PayloadVerified,
        generation,
        revision,
        fingerprint,
    );
    ProviderSampleIdentity::new(source, sequence, event_time_us, receive_time_us).ok()
}
