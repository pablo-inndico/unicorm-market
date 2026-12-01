use super::*;
use crate::positioning::{
    TopTraderPositionAccess, TopTraderPositionOutputRefusal as Refusal,
    TopTraderPositionRequestAdmission as Admission, TopTraderPositionRequestFailure as Failure,
    parse_top_trader_position_ratio_response,
};
use crate::sampled_worker::{
    RequestAttempt, SampledEndpoint, SampledFailureKind, SampledHttpRequest, SampledHttpResponse,
    SampledOutputRefusal,
};
use std::sync::atomic::Ordering;

pub(super) struct Endpoint {
    pub(super) url: String,
    pub(super) request: TopTraderPositionRatioRequest,
    pub(super) provenance: SourceProvenanceAuthority,
    pub(super) custody: Option<Arc<dyn TopTraderPositionRequestCustody>>,
    pub(super) credential: MarketDataCredential,
    pub(super) rejected: Arc<AtomicBool>,
}
impl SampledEndpoint for Endpoint {
    type Request = TopTraderPositionRatioRequest;
    type Output = TopTraderPositionRatioResponse;
    fn authenticated_route(&self) -> crate::sampled_worker::AuthenticatedSampledRoute {
        crate::sampled_worker::AuthenticatedSampledRoute::Position
    }
    fn authorization(&self) -> Option<MarketDataCredential> {
        Some(self.credential.clone())
    }
    fn request(&mut self, sequence: u64) -> Result<(Self::Request, SampledHttpRequest), String> {
        match self.request_attempt(sequence)? {
            RequestAttempt::Ready(typed, wire) => Ok((typed, wire)),
            RequestAttempt::Deferred => Err("top-position request admission deferred".into()),
        }
    }
    fn request_attempt(&mut self, sequence: u64) -> Result<RequestAttempt<Self::Request>, String> {
        if sequence == 0 {
            return Err("invalid top-position request ordinal".into());
        }
        if self.rejected.load(Ordering::Acquire) {
            return Err("top-position access rejected; new credential generation required".into());
        }
        let mut typed = self.request;
        typed.request_sequence = sequence;
        typed.access = TopTraderPositionAccess::Ready {
            rotation_generation: self.credential.rotation_generation(),
        };
        let provenance = match &self.custody {
            Some(custody) => match custody
                .try_bind(typed)
                .map_err(|_| "top-position request custody refused")?
            {
                Admission::Bound(provenance) => provenance,
                Admission::Deferred => return Ok(RequestAttempt::Deferred),
            },
            None => self.provenance.load(),
        };
        if provenance.source_revision == 0 {
            return Err("invalid top-position request provenance".into());
        }
        typed.source_revision = provenance.source_revision;
        typed.source_fingerprint = provenance.source_fingerprint;
        let wire = SampledHttpRequest {
            url: self.url.clone(),
            source_revision: typed.source_revision,
            source_fingerprint: typed.source_fingerprint,
            sampler_generation: typed.sampler_generation,
            request_sequence: sequence,
            provider_weight: 0,
        };
        Ok(RequestAttempt::Ready(typed, wire))
    }
    fn credential_rejected(&mut self, request: &Self::Request, rotation_generation: u64) {
        if rotation_generation != self.credential.rotation_generation()
            || request.access
                != (TopTraderPositionAccess::Ready {
                    rotation_generation,
                })
            || request.sampler_generation != self.request.sampler_generation
            || self.rejected.swap(true, Ordering::AcqRel)
        {
            return;
        }
        if let Some(custody) = &self.custody {
            custody.request_failed(
                *request,
                Failure::AccessRejected {
                    rotation_generation,
                },
            );
        }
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
                || request.symbol != self.request.symbol
                || request.market_family != self.request.market_family
                || request.period_us != self.request.period_us
                || request.sampler_generation != self.request.sampler_generation
                || request.access
                    != (TopTraderPositionAccess::Ready {
                        rotation_generation: self.credential.rotation_generation(),
                    })
            {
                return Err("top-position response provenance mismatch".into());
            }
            let body = std::str::from_utf8(&response.body)
                .map_err(|_| "top-position response is not UTF-8")?;
            parse_top_trader_position_ratio_response(
                body,
                &request,
                response.request_started_us,
                response.received_at_us,
            )
            .map_err(|error| error.to_string())
        })();
        if result.is_err() {
            if let Some(custody) = &self.custody {
                custody.request_failed(request, Failure::Parse);
            }
        }
        result
    }
    fn output_refused(&mut self, output: &Self::Output, reason: SampledOutputRefusal) {
        if let Some(custody) = &self.custody {
            let reason = match reason {
                SampledOutputRefusal::Full => Refusal::Full,
                SampledOutputRefusal::Disconnected => Refusal::Disconnected,
                SampledOutputRefusal::AccountingUnavailable => Refusal::AccountingUnavailable,
            };
            custody.output_refused(*output, reason);
        }
    }
    fn request_failed(&mut self, request: &Self::Request, reason: SampledFailureKind) {
        if let Some(custody) = &self.custody {
            let reason = match reason {
                SampledFailureKind::Cancelled => Failure::Cancelled,
                SampledFailureKind::Timeout => Failure::Timeout,
                SampledFailureKind::Dns => Failure::Dns,
                SampledFailureKind::Transport => Failure::Transport,
                SampledFailureKind::Protocol => Failure::Protocol,
                SampledFailureKind::RateLimited => Failure::RateLimited,
                SampledFailureKind::Oversized => Failure::Oversized,
            };
            custody.request_failed(*request, reason);
        }
    }
}
