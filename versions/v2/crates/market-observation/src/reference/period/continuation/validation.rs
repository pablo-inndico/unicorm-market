use super::*;
use crate::{
    ReferenceAdmission, ReferenceContinuationError as Error, ReferenceFact,
    reference::state::continuation::facts,
};
use v2_runtime_core::SharedSettingsSnapshot;

impl ProviderBasisContinuationState {
    pub(in crate::reference) fn validate(
        &self,
        s: &SharedSettingsSnapshot,
        cut: u64,
        root_last: Option<ReferenceAdmission>,
    ) -> Result<(), Error> {
        let expected = ProviderBasisPolicy {
            stale_after_us: s.candidate().stale_after_us,
            max_cross_source_skew_us: s.candidate().max_cross_source_skew_us,
        };
        Error::ensure(self.policy == expected, "periods.policy", None)?;
        let seed = self.retained.iter().any(Option::is_some)
            || self.checkpoints.latest_spot.is_some()
            || self.checkpoints.latest_perpetual.is_some();
        Error::ensure(
            seed == self.last_admission.is_some(),
            "periods.admission",
            None,
        )?;
        if let Some(last) = self.last_admission {
            Error::ensure(
                facts::admission(last, cut) && facts::precedes(last, root_last),
                "periods.admission",
                None,
            )?;
        }
        let mut saw_value = false;
        let mut prior_start = None;
        for (i, slot) in self.retained.iter().enumerate() {
            let Some(value) = *slot else {
                Error::ensure(!saw_value, "periods.retained.layout", Some(i))?;
                continue;
            };
            saw_value = true;
            Error::ensure(
                prior_start.is_none_or(|prior| prior < value.period_start_us),
                "periods.retained.order",
                Some(i),
            )?;
            prior_start = Some(value.period_start_us);
            facts::fact(
                ReferenceFact::ProviderBasis(value),
                value.admission,
                s,
                cut,
                "periods.retained",
                Some(i),
            )?;
            Error::ensure(
                facts::precedes(value.admission, self.last_admission),
                "periods.admission",
                Some(i),
            )?;
            let candidate = ProviderBasisCandidate {
                identity: value.identity,
                contract_type: value.contract_type,
                period: value.period,
                period_start_us: value.period_start_us,
                index_price: value.index_price,
                futures_price: value.futures_price,
                absolute_basis: value.absolute_basis,
                basis_rate: value.basis_rate,
                annualized_basis_rate: value.annualized_basis_rate,
            };
            Error::ensure(
                validate_candidate(candidate, value.admission).is_ok(),
                "periods.retained",
                Some(i),
            )?;
            let end = period_end(candidate).ok();
            let close = end.and_then(|end| closure_time(end, self.policy).ok());
            let Some(close) = close else {
                return Err(Error {
                    path: "periods.retained.time",
                    index: Some(i),
                });
            };
            let equal = value.record_kind == ProviderBasisRecordKind::SameValueConfirmation;
            Error::ensure(
                value.provider_period_revision.is_some_and(|v| v > 0)
                    && matches!(
                        value.record_kind,
                        ProviderBasisRecordKind::ValueRevision
                            | ProviderBasisRecordKind::SameValueConfirmation
                    ),
                "periods.retained.revision",
                Some(i),
            )?;
            let expected = accepted_sample(
                candidate,
                value.admission,
                value.provider_period_revision,
                equal,
                value.identity.receive_time_us >= close,
            );
            Error::ensure(expected == value, "periods.retained.flags", Some(i))?;
        }
        self.checkpoints.validate(s, cut, self.last_admission, seed)
    }
}
