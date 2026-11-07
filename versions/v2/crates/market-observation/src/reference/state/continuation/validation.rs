use super::{ReferenceContinuationError as Error, ReferenceContinuationState as State, facts};
use crate::{DivergencePolicy, MarketFamily, ObservationFamily, ReferenceFact, SourceRoute};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn validate(state: &State, s: &SharedSettingsSnapshot, cut: u64) -> Result<(), Error> {
    Error::ensure(
        state.schema_version == State::SCHEMA_VERSION,
        "schema_version",
        None,
    )?;
    Error::ensure(
        state.settings_revision == s.revision()
            && state.settings_fingerprint == s.fingerprint()
            && state.pair.as_str() == s.pair().as_str(),
        "settings",
        None,
    )?;
    Error::ensure(
        state.divergence_policy
            == DivergencePolicy {
                stale_after_us: s.candidate().stale_after_us,
                max_cross_source_skew_us: s.candidate().max_cross_source_skew_us,
            },
        "policy",
        None,
    )?;
    macro_rules! slot {
        ($field:ident, $kind:ident) => {
            if let Some(v) = state.$field {
                facts::fact(
                    ReferenceFact::$kind(v.fact),
                    v.admission,
                    s,
                    cut,
                    stringify!($field),
                    None,
                )?;
                Error::ensure(
                    facts::precedes(v.admission, state.last_admission),
                    "admissions",
                    None,
                )?;
            }
        };
    }
    slot!(spot, SpotTrade);
    slot!(perpetual, PerpetualTrade);
    slot!(mark, Mark);
    slot!(index, Index);
    slot!(settlement, EstimatedSettlement);
    slot!(funding, CurrentFunding);
    slot!(funding_policy, FundingPolicy);
    for (value, family, route, path) in [
        (
            state.funding_policy_quality,
            ObservationFamily::FundingPolicy,
            SourceRoute::FundingPolicy,
            "funding_policy_quality",
        ),
        (
            state.provider_basis_quality,
            ObservationFamily::ProviderBasis,
            SourceRoute::ProviderBasis,
            "provider_basis_quality",
        ),
    ] {
        if let Some(v) = value {
            Error::ensure(
                v.fact.family == family
                    && v.fact.is_semantically_valid()
                    && facts::identity(
                        v.fact.identity,
                        v.admission,
                        s,
                        cut,
                        MarketFamily::UsdM,
                        route,
                    ),
                path,
                None,
            )?;
            Error::ensure(
                facts::precedes(v.admission, state.last_admission),
                "admissions",
                None,
            )?;
        }
    }
    if let Some(last) = state.last_admission {
        Error::ensure(facts::admission(last, cut), "admissions", None)?;
    }
    state.periods.validate(s, cut, state.last_admission)?;
    let cp = state.periods.checkpoints;
    Error::ensure(
        facts::same_spot(state.spot, cp.latest_spot),
        "periods.checkpoints.latest_spot",
        None,
    )?;
    Error::ensure(
        facts::same_perpetual(state.perpetual, cp.latest_perpetual),
        "periods.checkpoints.latest_perpetual",
        None,
    )?;
    coherent(state)?;
    coherent_payloads(state)
}

fn coherent(s: &State) -> Result<(), Error> {
    let cp = s.periods.checkpoints;
    let admissions = [
        s.last_admission,
        s.periods.last_admission,
        s.spot.map(|v| v.admission),
        s.perpetual.map(|v| v.admission),
        s.mark.map(|v| v.admission),
        s.index.map(|v| v.admission),
        s.settlement.map(|v| v.admission),
        s.funding.map(|v| v.admission),
        s.funding_policy.map(|v| v.admission),
        s.funding_policy_quality.map(|v| v.admission),
        s.provider_basis_quality.map(|v| v.admission),
        s.periods.retained[0].map(|v| v.admission),
        s.periods.retained[1].map(|v| v.admission),
        s.periods.retained[2].map(|v| v.admission),
        cp.latest_spot.map(|v| v.admission),
        cp.latest_perpetual.map(|v| v.admission),
        cp.frozen[0].and_then(|v| v.spot).map(|v| v.admission),
        cp.frozen[0].and_then(|v| v.perpetual).map(|v| v.admission),
        cp.frozen[1].and_then(|v| v.spot).map(|v| v.admission),
        cp.frozen[1].and_then(|v| v.perpetual).map(|v| v.admission),
        cp.frozen[2].and_then(|v| v.spot).map(|v| v.admission),
        cp.frozen[2].and_then(|v| v.perpetual).map(|v| v.admission),
    ];
    // Closed cardinality22: no source-history scan or new live admission clock.
    for (i, slot) in admissions.iter().enumerate() {
        let Some(a) = slot else {
            continue;
        };
        for b in admissions.iter().flatten() {
            let valid = if a.admission_ordinal == b.admission_ordinal {
                a.admission_time_us == b.admission_time_us
            } else {
                a.admission_ordinal > b.admission_ordinal
                    || a.admission_time_us <= b.admission_time_us
            };
            Error::ensure(valid, "admissions.coherence", Some(i))?;
        }
    }
    Ok(())
}

fn coherent_payloads(s: &State) -> Result<(), Error> {
    use facts::Held;
    let cp = s.periods.checkpoints;
    macro_rules! fact {
        ($slot:expr, $kind:ident) => {
            $slot.map(|v| (v.admission, Held::Fact(ReferenceFact::$kind(v.fact))))
        };
    }
    let rows = [
        fact!(s.spot, SpotTrade),
        fact!(s.perpetual, PerpetualTrade),
        fact!(s.mark, Mark),
        fact!(s.index, Index),
        fact!(s.settlement, EstimatedSettlement),
        fact!(s.funding, CurrentFunding),
        fact!(s.funding_policy, FundingPolicy),
        s.funding_policy_quality
            .map(|v| (v.admission, Held::Quality(v.fact))),
        s.provider_basis_quality
            .map(|v| (v.admission, Held::Quality(v.fact))),
        s.periods.retained[0].map(|v| (v.admission, Held::Fact(ReferenceFact::ProviderBasis(v)))),
        s.periods.retained[1].map(|v| (v.admission, Held::Fact(ReferenceFact::ProviderBasis(v)))),
        s.periods.retained[2].map(|v| (v.admission, Held::Fact(ReferenceFact::ProviderBasis(v)))),
        fact!(cp.latest_spot, SpotTrade),
        fact!(cp.latest_perpetual, PerpetualTrade),
        fact!(cp.frozen[0].and_then(|v| v.spot), SpotTrade),
        fact!(cp.frozen[0].and_then(|v| v.perpetual), PerpetualTrade),
        fact!(cp.frozen[1].and_then(|v| v.spot), SpotTrade),
        fact!(cp.frozen[1].and_then(|v| v.perpetual), PerpetualTrade),
        fact!(cp.frozen[2].and_then(|v| v.spot), SpotTrade),
        fact!(cp.frozen[2].and_then(|v| v.perpetual), PerpetualTrade),
    ];
    // Closed cardinality20: duplicate admissions describe the same input turn.
    for (i, row) in rows.iter().enumerate() {
        let Some((a, payload)) = row else {
            continue;
        };
        for (b, other) in rows.iter().flatten() {
            Error::ensure(
                a.admission_ordinal != b.admission_ordinal || payload.compatible(*other),
                "admissions.payload",
                Some(i),
            )?;
        }
    }
    Ok(())
}
