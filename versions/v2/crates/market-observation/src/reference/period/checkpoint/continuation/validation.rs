use super::*;
use crate::{
    ReferenceAdmission, ReferenceContinuationError as Error, ReferenceFact,
    reference::state::continuation::facts,
};
use v2_runtime_core::SharedSettingsSnapshot;

impl BoundaryCheckpointContinuationState {
    pub(in crate::reference) fn validate(
        &self,
        s: &SharedSettingsSnapshot,
        cut: u64,
        period_last: Option<ReferenceAdmission>,
        seed: bool,
    ) -> Result<(), Error> {
        Error::ensure(
            self.policy
                == ProviderBasisPolicy {
                    stale_after_us: s.candidate().stale_after_us,
                    max_cross_source_skew_us: s.candidate().max_cross_source_skew_us,
                },
            "periods.checkpoints.policy",
            None,
        )?;
        Error::ensure(
            self.next_boundary_us.is_some() == seed,
            "periods.checkpoints.pending",
            None,
        )?;
        if let Some(v) = self.latest_spot {
            input_spot(v, s, cut, period_last, None)?;
        }
        if let Some(v) = self.latest_perpetual {
            input_perpetual(v, s, cut, period_last, None)?;
        }
        let mut gap = false;
        let mut previous: Option<u64> = None;
        let mut previous_spot = None;
        let mut previous_perpetual = None;
        for (i, slot) in self.frozen.iter().enumerate() {
            let Some(cp) = *slot else {
                gap = true;
                continue;
            };
            Error::ensure(
                cp.basis.metric.value.is_none_or(f64::is_finite),
                "periods.checkpoints.frozen.measurement",
                Some(i),
            )?;
            Error::ensure(
                seed && !gap
                    && cp.period_end_us <= cut
                    && previous
                        .is_none_or(|prior| prior.checked_add(PERIOD_US) == Some(cp.period_end_us)),
                "periods.checkpoints.frozen.layout",
                Some(i),
            )?;
            previous = Some(cp.period_end_us);
            if let Some(v) = cp.spot {
                input_spot(v, s, cp.period_end_us, period_last, Some(i))?;
                Error::ensure(
                    previous_spot.is_none_or(|prior| facts::precedes(prior, Some(v.admission))),
                    "periods.checkpoints.frozen.spot.order",
                    Some(i),
                )?;
                previous_spot = Some(v.admission);
                Error::ensure(
                    facts::precedes(v.admission, self.latest_spot.map(|x| x.admission)),
                    "periods.checkpoints.frozen.spot",
                    Some(i),
                )?;
            }
            if let Some(v) = cp.perpetual {
                input_perpetual(v, s, cp.period_end_us, period_last, Some(i))?;
                Error::ensure(
                    previous_perpetual
                        .is_none_or(|prior| facts::precedes(prior, Some(v.admission))),
                    "periods.checkpoints.frozen.perpetual.order",
                    Some(i),
                )?;
                previous_perpetual = Some(v.admission);
                Error::ensure(
                    facts::precedes(v.admission, self.latest_perpetual.map(|x| x.admission)),
                    "periods.checkpoints.frozen.perpetual",
                    Some(i),
                )?;
            }
            let policy = DivergencePolicy {
                stale_after_us: self.policy.stale_after_us,
                max_cross_source_skew_us: self.policy.max_cross_source_skew_us,
            };
            let expected = SpotPerpetualBasisReducer::new(policy).assess(
                cp.spot.as_ref().map(|v| &v.fact),
                cp.perpetual.as_ref().map(|v| &v.fact),
                cp.period_end_us,
            );
            Error::ensure(
                expected == cp.basis
                    && expected.metric.value.map(f64::to_bits)
                        == cp.basis.metric.value.map(f64::to_bits),
                "periods.checkpoints.frozen.basis",
                Some(i),
            )?;
        }
        if let Some(end) = previous {
            Error::ensure(
                end.checked_add(PERIOD_US) == self.next_boundary_us,
                "periods.checkpoints.pending",
                None,
            )?;
        } else if let Some(next) = self.next_boundary_us {
            Error::ensure(
                next.saturating_sub(cut) <= PERIOD_US,
                "periods.checkpoints.pending",
                None,
            )?;
        }
        Ok(())
    }
}

fn input_spot(
    v: AdmittedReferenceFact<SpotTradePriceFact>,
    s: &SharedSettingsSnapshot,
    cut: u64,
    last: Option<ReferenceAdmission>,
    index: Option<usize>,
) -> Result<(), Error> {
    facts::fact(
        ReferenceFact::SpotTrade(v.fact),
        v.admission,
        s,
        cut,
        "periods.checkpoints.spot",
        index,
    )?;
    Error::ensure(
        facts::precedes(v.admission, last),
        "periods.admission",
        index,
    )
}
fn input_perpetual(
    v: AdmittedReferenceFact<PerpetualTradePriceFact>,
    s: &SharedSettingsSnapshot,
    cut: u64,
    last: Option<ReferenceAdmission>,
    index: Option<usize>,
) -> Result<(), Error> {
    facts::fact(
        ReferenceFact::PerpetualTrade(v.fact),
        v.admission,
        s,
        cut,
        "periods.checkpoints.perpetual",
        index,
    )?;
    Error::ensure(
        facts::precedes(v.admission, last),
        "periods.admission",
        index,
    )
}
