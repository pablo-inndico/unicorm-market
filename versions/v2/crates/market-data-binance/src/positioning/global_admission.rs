//! F1-only typed pre-binding admission; no callback waits or duplicate binding.
use super::*;
use crate::{positioning::GlobalAccountRequestAdmission as A, sampled_worker::RequestAttempt};
impl Endpoint {
    pub(super) fn prepare_admission(
        &mut self,
        sequence: u64,
    ) -> Result<RequestAttempt<GlobalAccountRatioRequest>, String> {
        let mut typed = self.request;
        typed.request_sequence = sequence;
        let provenance = match &self.custody {
            Some(custody) => match custody
                .try_bind(typed)
                .map_err(|_| "global-account request custody refused".to_owned())?
            {
                A::Bound(provenance) => provenance,
                A::Deferred => return Ok(RequestAttempt::Deferred),
            },
            None => self.provenance.load(),
        };
        if sequence == 0 || provenance.source_revision == 0 {
            return Err("invalid global-account request provenance".to_owned());
        }
        typed.source_revision = provenance.source_revision;
        typed.source_fingerprint = provenance.source_fingerprint;
        Ok(RequestAttempt::Ready(
            typed,
            SampledHttpRequest {
                url: self.url.clone(),
                source_revision: typed.source_revision,
                source_fingerprint: typed.source_fingerprint,
                sampler_generation: typed.sampler_generation,
                request_sequence: sequence,
                provider_weight: 0,
            },
        ))
    }
}
