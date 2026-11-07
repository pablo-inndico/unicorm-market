use v2_market_dataset::ReferenceRecordContext;
use v2_market_observation::{
    DataClass, DivergencePolicy, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderBasisCandidate, ProviderBasisPolicy,
    ReferenceAdmission, ReferenceFactBatch, ReferenceObservationReducer,
    ReferenceObservationSnapshot, ReferenceStateError, TypedObservation,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) mod continuation;

/// Failure owned by the bounded runtime reference projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReferenceOwnerError {
    InvalidConfiguration,
    AdmissionOverflow,
    TimerIdentityUnavailable,
    InvalidState(ReferenceStateError),
}

/// One accepted reference row and the exact state/context produced by it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ReferenceOwnerUpdate {
    pub(super) observation: TypedObservation,
    pub(super) context: ReferenceRecordContext,
    pub(super) snapshot: ReferenceObservationSnapshot,
}

/// Single-threaded, fixed-state owner for causal reference admission.
pub(super) struct ReferenceOwner {
    reducer: ReferenceObservationReducer,
    stale_after_us: u64,
    max_cross_source_skew_us: u64,
    next_admission_ordinal: u64,
    latest: Option<ReferenceObservationSnapshot>,
}

impl ReferenceOwner {
    pub(super) fn new(settings: &SharedSettingsSnapshot) -> Result<Self, ReferenceOwnerError> {
        let candidate = settings.candidate();
        let pair = PairIdentity::new(candidate.pair().as_str())
            .map_err(|_| ReferenceOwnerError::InvalidConfiguration)?;
        let divergence =
            DivergencePolicy::new(candidate.stale_after_us, candidate.max_cross_source_skew_us)
                .map_err(|_| ReferenceOwnerError::InvalidConfiguration)?;
        let provider =
            ProviderBasisPolicy::new(candidate.stale_after_us, candidate.max_cross_source_skew_us)
                .map_err(|_| ReferenceOwnerError::InvalidConfiguration)?;
        Ok(Self {
            reducer: ReferenceObservationReducer::new(
                settings.revision(),
                settings.fingerprint(),
                pair,
                divergence,
                provider,
            ),
            stale_after_us: candidate.stale_after_us,
            max_cross_source_skew_us: candidate.max_cross_source_skew_us,
            next_admission_ordinal: 1,
            latest: None,
        })
    }

    pub(super) fn apply(
        &mut self,
        observation: TypedObservation,
        admitted_at_us: u64,
    ) -> Result<Option<ReferenceOwnerUpdate>, ReferenceOwnerError> {
        if let ObservationPayload::ReferenceSourceQuality(quality) = observation.payload {
            if quality.identity != observation.header.sample
                || quality.family != observation.header.family
                || quality.limitations != observation.header.limitations
            {
                return Err(ReferenceOwnerError::InvalidState(
                    ReferenceStateError::InvalidFact,
                ));
            }
            let admission = ReferenceAdmission::new(
                admitted_at_us.max(quality.identity.receive_time_us),
                self.next_admission_ordinal,
            )
            .map_err(|_| ReferenceOwnerError::AdmissionOverflow)?;
            self.reducer
                .accept_source_quality(quality, admission)
                .map_err(ReferenceOwnerError::InvalidState)?;
            return self.finish_update(observation, admission).map(Some);
        }
        if let ObservationPayload::ProviderBasis {
            contract_type,
            period,
            period_start_us,
            index_price,
            futures_price,
            absolute_basis,
            basis_rate,
            annualized_basis_rate,
            ..
        } = observation.payload
        {
            return self
                .apply_provider_candidate(
                    ProviderBasisCandidate {
                        identity: observation.header.sample,
                        contract_type,
                        period,
                        period_start_us,
                        index_price,
                        futures_price,
                        absolute_basis,
                        basis_rate,
                        annualized_basis_rate,
                    },
                    admitted_at_us,
                )
                .map(Some);
        }
        let Some(batch) = ReferenceFactBatch::from_observation(&observation) else {
            return Ok(None);
        };
        let admission = ReferenceAdmission::new(
            admitted_at_us.max(observation.header.sample.receive_time_us),
            self.next_admission_ordinal,
        )
        .map_err(|_| ReferenceOwnerError::AdmissionOverflow)?;
        self.reducer
            .accept_batch(&batch, admission)
            .map_err(ReferenceOwnerError::InvalidState)?;
        self.finish_update(observation, admission).map(Some)
    }

    pub(super) fn apply_provider_candidate(
        &mut self,
        candidate: ProviderBasisCandidate,
        admitted_at_us: u64,
    ) -> Result<ReferenceOwnerUpdate, ReferenceOwnerError> {
        let admission = ReferenceAdmission::new(
            admitted_at_us.max(candidate.identity.receive_time_us),
            self.next_admission_ordinal,
        )
        .map_err(|_| ReferenceOwnerError::AdmissionOverflow)?;
        let sample = self
            .reducer
            .accept_provider_candidate(candidate, admission)
            .map_err(ReferenceOwnerError::InvalidState)?;
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::ProviderBasis,
                sample.identity,
                sample.limitations.iter(),
            ),
            ObservationPayload::ProviderBasis {
                contract_type: sample.contract_type,
                period: sample.period,
                period_start_us: sample.period_start_us,
                index_price: sample.index_price,
                futures_price: sample.futures_price,
                absolute_basis: sample.absolute_basis,
                basis_rate: sample.basis_rate,
                annualized_basis_rate: sample.annualized_basis_rate,
                provider_period_revision: sample.provider_period_revision,
                record_kind: sample.record_kind,
                is_new_value: sample.is_new_value,
                closed_at_confirmation: sample.closed_at_confirmation,
            },
        );
        self.finish_update(observation, admission)
    }

    #[must_use]
    pub(super) const fn snapshot(&self) -> Option<ReferenceObservationSnapshot> {
        self.latest
    }

    pub(super) fn on_timer(
        &mut self,
        timer_us: u64,
    ) -> Result<Option<ReferenceOwnerUpdate>, ReferenceOwnerError> {
        let admission = ReferenceAdmission::new(timer_us, self.next_admission_ordinal)
            .map_err(|_| ReferenceOwnerError::AdmissionOverflow)?;
        if !self
            .reducer
            .accept_timer(timer_us, admission)
            .map_err(ReferenceOwnerError::InvalidState)?
        {
            return Ok(None);
        }
        let snapshot = self.reducer.snapshot(timer_us);
        let identity =
            timer_identity(&snapshot).ok_or(ReferenceOwnerError::TimerIdentityUnavailable)?;
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::V2DerivedMetric,
                ObservationFamily::ProviderBasis,
                identity,
                [],
            ),
            ObservationPayload::ReferenceCheckpoint { timer_us },
        );
        self.finish_update(observation, admission).map(Some)
    }

    fn finish_update(
        &mut self,
        observation: TypedObservation,
        admission: ReferenceAdmission,
    ) -> Result<ReferenceOwnerUpdate, ReferenceOwnerError> {
        self.next_admission_ordinal = self
            .next_admission_ordinal
            .checked_add(1)
            .ok_or(ReferenceOwnerError::AdmissionOverflow)?;
        let snapshot = self.reducer.snapshot(admission.admission_time_us);
        let context = ReferenceRecordContext::from_snapshot(
            admission,
            self.stale_after_us,
            self.max_cross_source_skew_us,
            &snapshot,
        );
        self.latest = Some(snapshot);
        Ok(ReferenceOwnerUpdate {
            observation,
            context,
            snapshot,
        })
    }
}

fn timer_identity(
    snapshot: &ReferenceObservationSnapshot,
) -> Option<v2_market_observation::ProviderSampleIdentity> {
    let boundary = snapshot
        .periods
        .checkpoints
        .iter()
        .flatten()
        .max_by_key(|checkpoint| checkpoint.period_end_us)?;
    let boundary_identity = match (boundary.spot, boundary.perpetual) {
        (Some(spot), Some(perpetual)) => {
            if spot.admission.admission_ordinal >= perpetual.admission.admission_ordinal {
                Some(spot.fact.identity)
            } else {
                Some(perpetual.fact.identity)
            }
        }
        (Some(spot), None) => Some(spot.fact.identity),
        (None, Some(perpetual)) => Some(perpetual.fact.identity),
        (None, None) => None,
    };
    boundary_identity.or_else(|| snapshot.periods.latest.map(|sample| sample.identity))
}
