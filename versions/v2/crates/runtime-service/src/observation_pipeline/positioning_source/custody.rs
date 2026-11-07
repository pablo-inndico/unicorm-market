use super::*;
use v2_market_data_binance::positioning::GlobalAccountRequestAdmission as Admission;
#[cfg(test)]
#[path = "admission_spec.rs"]
mod admission_spec;
impl GlobalAccountRequestCustody for PositioningCustody {
    fn bind(&self, request: Request) -> Result<SourceProvenance, Error> {
        match self.bind_attempt(request)? {
            Admission::Bound(provenance) => Ok(provenance),
            Admission::Deferred => Err(Error::Unavailable),
        }
    }
    fn try_bind(&self, request: Request) -> Result<Admission, Error> {
        self.bind_attempt(request)
    }
    fn output_refused(&self, response: Response, reason: GlobalAccountOutputRefusal) {
        self.notice(
            global_response_request(&response),
            CustodyOutcome::Refused(response, reason),
        );
    }
    fn request_failed(&self, request: Request, reason: GlobalAccountRequestFailure) {
        self.notice(request, CustodyOutcome::Failed(request, reason));
    }
    fn retire(&self) {
        if self.retired.swap(true, Ordering::AcqRel) {
            return;
        }
        match self.state.try_lock() {
            Ok(state) if state.slots.iter().flatten().all(|b| b.outcome.is_some()) => {}
            _ => self.unknown(),
        }
    }
}
impl PositioningCustody {
    fn bind_attempt(&self, mut request: Request) -> Result<Admission, Error> {
        self.available()?;
        let mut state = match self.state.try_lock() {
            Ok(state) => state,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(Admission::Deferred),
            Err(std::sync::TryLockError::Poisoned(_)) => return Err(Error::Unavailable),
        };
        self.available()?;
        if request.sampler_generation == 0
            || request.sampler_generation != state.generation
            || request.market_family != FuturesMarketFamily::UsdM
            || request.symbol.as_str() != state.current.candidate().pair().as_str()
            || request.period_us != GLOBAL_ACCOUNT_PERIOD_US
        {
            return Err(Error::InvalidIdentity);
        }
        if state.last_sequence.checked_add(1) != Some(request.request_sequence)
            || request.request_sequence == 0
        {
            return Err(Error::InvalidSequence);
        }
        let index = state
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or(Error::Capacity)?;
        if requested_bytes(&state, &state.current)? > SETTINGS_BYTES {
            return Err(Error::Budget);
        }
        let provenance =
            SourceProvenance::new(state.current.revision(), state.current.fingerprint());
        request.source_revision = provenance.source_revision;
        request.source_fingerprint = provenance.source_fingerprint;
        state.slots[index] = Some(Binding {
            request,
            settings: state.current.clone(),
            outcome: None,
        });
        state.last_sequence = request.request_sequence;
        Ok(Admission::Bound(provenance))
    }

    fn notice(&self, request: Request, outcome: CustodyOutcome) {
        let Ok(mut state) = self.state.try_lock() else {
            self.unknown();
            return;
        };
        let Some(binding) = state
            .slots
            .iter_mut()
            .flatten()
            .find(|b| b.request == request && b.outcome.is_none())
        else {
            self.unknown();
            return;
        };
        binding.outcome = Some(outcome);
    }
}
