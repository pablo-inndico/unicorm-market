use super::*;
use v2_market_data_binance::positioning::TopTraderPositionRequestAdmission as Admission;

impl TopTraderPositionRequestCustody for TopPositionCustody {
    fn try_bind(&self, request: Request) -> Result<Admission, Error> {
        self.bind_attempt(request)
    }
    fn output_refused(&self, response: Response, reason: TopTraderPositionOutputRefusal) {
        self.notice(
            top_position_response_request(&response),
            CustodyOutcome::Refused(response, reason),
        );
    }
    fn request_failed(&self, request: Request, reason: TopTraderPositionRequestFailure) {
        if let TopTraderPositionRequestFailure::AccessRejected {
            rotation_generation,
        } = reason
        {
            if rotation_generation == 0
                || request.access
                    != (v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
                        rotation_generation,
                    })
            {
                self.unknown();
                return;
            }
            let Ok(mut state) = self.state.try_lock() else {
                self.unknown();
                self.access.block();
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
            binding.outcome = Some(CustodyOutcome::Failed(request, reason));
            let source = v2_market_observation::SourceIdentity::new(
                v2_market_observation::VenueId::Binance,
                v2_market_observation::MarketFamily::UsdM,
                v2_market_observation::PairIdentity::new(request.symbol.as_str())
                    .expect("validated F3 pair"),
                v2_market_observation::SourceRoute::TopTraderPositionRatio,
                v2_market_observation::IdentityProvenance::RouteConfigured,
                request.sampler_generation,
                binding.settings.revision(),
                binding.settings.fingerprint(),
            );
            self.access.retain_seed(source, request.request_sequence);
            return;
        }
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
impl TopPositionCustody {
    fn bind_attempt(&self, mut request: Request) -> Result<Admission, Error> {
        self.available()?;
        if self.access.blocked() {
            return Err(Error::Unavailable);
        }
        let mut state = match self.state.try_lock() {
            Ok(state) => state,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(Admission::Deferred),
            Err(std::sync::TryLockError::Poisoned(_)) => return Err(Error::Unavailable),
        };
        self.available()?;
        let v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
            rotation_generation,
        } = request.access
        else {
            return Err(Error::InvalidIdentity);
        };
        if rotation_generation == 0 || state.rotation != 0 && state.rotation != rotation_generation
        {
            return Err(Error::InvalidIdentity);
        }
        if request.sampler_generation == 0
            || request.sampler_generation != state.generation
            || request.market_family != FuturesMarketFamily::UsdM
            || request.symbol.as_str() != state.current.candidate().pair().as_str()
            || request.period_us != TOP_TRADER_POSITION_PERIOD_US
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
        state.rotation = rotation_generation;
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
