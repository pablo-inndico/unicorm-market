use super::CachedInput;
use super::ReferenceShellState;
use crate::observation_pipeline::shell_state::{ShellStateError, ensure, scope};
use crate::observation_pipeline::shell_state::{metric, precedes};
use v2_market_observation::REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION;
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn state(
    s: &ReferenceShellState,
    expected: &SharedSettingsSnapshot,
    cut: u64,
) -> Result<(), ShellStateError> {
    ensure(
        s.schema_version == ReferenceShellState::SCHEMA_VERSION,
        "reference.schema",
    )?;
    scope(&s.settings, expected)?;
    ensure(
        s.stale_after_us == expected.candidate().stale_after_us
            && s.max_cross_source_skew_us == expected.candidate().max_cross_source_skew_us,
        "reference.policy",
    )?;
    ensure(
        s.next_admission_ordinal
            == s.domain
                .last_admission
                .map_or(1, |a| a.admission_ordinal.saturating_add(1)),
        "reference.next",
    )?;
    if let Some(cache) = s.latest {
        ensure(
            cache.schema_version == REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION
                && cache.settings_revision == expected.revision()
                && cache.settings_fingerprint == expected.fingerprint()
                && cache.published_at_us <= cut,
            "reference.cache.scope",
        )?;
        ensure(
            cache.latest_admission.is_some_and(|a| {
                a.admission_ordinal > 0
                    && a.admission_ordinal < s.next_admission_ordinal
                    && a.admission_time_us <= cache.published_at_us
            }),
            "reference.cache.admission",
        )?;
        ensure(
            precedes(cache.latest_admission.unwrap(), s.domain.last_admission),
            "reference.cache.frontier",
        )?;
        ensure(
            s.domain.last_admission.is_some_and(|a| {
                a.admission_ordinal == u64::MAX || cache.latest_admission == Some(a)
            }),
            "reference.cache.current_frontier",
        )?;
        let held = super::domain_rows(&s.domain);
        for (at, input) in rows(&cache).iter().flatten() {
            for (other_at, other) in held.iter().flatten() {
                ensure(
                    at.admission_ordinal != other_at.admission_ordinal
                        || (at.admission_time_us == other_at.admission_time_us
                            && input.compatible(*other)),
                    "reference.cache.domain_crosslink",
                )?;
            }
        }
        cached(&cache, expected)?;
    } else {
        ensure(
            s.domain
                .last_admission
                .is_none_or(|a| a.admission_ordinal == u64::MAX),
            "reference.cache.absent",
        )?;
    }
    Ok(())
}

fn rows(c: &ReferenceObservationSnapshot) -> [Option<(ReferenceAdmission, CachedInput)>; 16] {
    macro_rules! f {
        ($v:expr, $k:ident) => {
            $v.map(|v| (v.admission, CachedInput::Fact(ReferenceFact::$k(v.fact))))
        };
    }
    let cp = c.periods.checkpoints;
    [
        f!(c.spot_trade, SpotTrade),
        f!(c.perpetual_trade, PerpetualTrade),
        f!(c.mark, Mark),
        f!(c.index, Index),
        f!(c.estimated_settlement, EstimatedSettlement),
        f!(c.current_funding, CurrentFunding),
        f!(c.funding_policy, FundingPolicy),
        c.funding_policy_quality
            .map(|v| (v.admission, CachedInput::Quality(v.fact))),
        c.provider_basis_quality
            .map(|v| (v.admission, CachedInput::Quality(v.fact))),
        c.periods.latest.map(|v| {
            (
                v.admission,
                CachedInput::Fact(ReferenceFact::ProviderBasis(v)),
            )
        }),
        f!(cp[0].and_then(|v| v.spot), SpotTrade),
        f!(cp[0].and_then(|v| v.perpetual), PerpetualTrade),
        f!(cp[1].and_then(|v| v.spot), SpotTrade),
        f!(cp[1].and_then(|v| v.perpetual), PerpetualTrade),
        f!(cp[2].and_then(|v| v.spot), SpotTrade),
        f!(cp[2].and_then(|v| v.perpetual), PerpetualTrade),
    ]
}
fn cached(
    c: &ReferenceObservationSnapshot,
    s: &SharedSettingsSnapshot,
) -> Result<(), ShellStateError> {
    ensure(
        c.periods.published_at_us == c.published_at_us
            && c.periods.retained_periods <= 3
            && (c.periods.retained_periods > 0) == c.periods.latest.is_some()
            && c.periods.retained_checkpoints == c.periods.checkpoints.iter().flatten().count(),
        "reference.cache.periods",
    )?;
    ensure(
        c.funding_policy_quality
            .is_none_or(|v| v.fact.family == ObservationFamily::FundingPolicy)
            && c.provider_basis_quality
                .is_none_or(|v| v.fact.family == ObservationFamily::ProviderBasis),
        "reference.cache.quality_role",
    )?;
    let inputs = rows(c);
    for &(at, input) in inputs.iter().flatten() {
        input.validate(at, s, c.published_at_us)?;
        ensure(
            precedes(at, c.latest_admission),
            "reference.cache.input_admission",
        )?;
        for &(other_at, other) in inputs.iter().flatten() {
            ensure(
                if at.admission_ordinal == other_at.admission_ordinal {
                    at.admission_time_us == other_at.admission_time_us && input.compatible(other)
                } else {
                    at.admission_ordinal > other_at.admission_ordinal
                        || at.admission_time_us <= other_at.admission_time_us
                },
                "reference.cache.coherence",
            )?;
        }
    }
    let policy = DivergencePolicy {
        stale_after_us: s.candidate().stale_after_us,
        max_cross_source_skew_us: s.candidate().max_cross_source_skew_us,
    };
    assessment(
        c.spot_perpetual_basis,
        SpotPerpetualBasisReducer::new(policy).assess(
            c.spot_trade.as_ref().map(|v| &v.fact),
            c.perpetual_trade.as_ref().map(|v| &v.fact),
            c.published_at_us,
        ),
        c.published_at_us,
    )?;
    assessment(
        c.mark_index_premium,
        MarkIndexPremiumReducer::new(policy).assess(
            c.mark.as_ref().map(|v| &v.fact),
            c.index.as_ref().map(|v| &v.fact),
            c.published_at_us,
        ),
        c.published_at_us,
    )?;
    let (mut gap, mut previous, mut spot, mut perpetual) = (false, None, None, None);
    for slot in c.periods.checkpoints {
        let Some(cp) = slot else {
            gap = true;
            continue;
        };
        ensure(
            !gap && cp.period_end_us <= c.published_at_us
                && previous.is_none_or(|p: u64| {
                    p.checked_add(ProviderBasisPeriod::FiveMinutes.duration_us())
                        == Some(cp.period_end_us)
                }),
            "reference.cache.checkpoint.layout",
        )?;
        previous = Some(cp.period_end_us);
        for (input, prior, latest) in [
            (
                cp.spot.map(|v| v.admission),
                &mut spot,
                c.spot_trade.map(|v| v.admission),
            ),
            (
                cp.perpetual.map(|v| v.admission),
                &mut perpetual,
                c.perpetual_trade.map(|v| v.admission),
            ),
        ] {
            if let Some(at) = input {
                ensure(
                    at.admission_time_us <= cp.period_end_us
                        && prior.is_none_or(|p| precedes(p, Some(at)))
                        && precedes(at, latest),
                    "reference.cache.checkpoint.input",
                )?;
                *prior = Some(at);
            }
        }
        assessment(
            cp.basis,
            SpotPerpetualBasisReducer::new(policy).assess(
                cp.spot.as_ref().map(|v| &v.fact),
                cp.perpetual.as_ref().map(|v| &v.fact),
                cp.period_end_us,
            ),
            cp.period_end_us,
        )?;
    }
    if let Some(p) = c.periods.latest {
        provider(p, s)?;
    }
    super::reconciliation(c)
}
fn assessment(
    actual: PriceDivergenceAssessment,
    expected: PriceDivergenceAssessment,
    cut: u64,
) -> Result<(), ShellStateError> {
    metric(&actual.metric, cut)?;
    ensure(
        actual == expected
            && actual.metric.value.map(f64::to_bits) == expected.metric.value.map(f64::to_bits),
        "reference.cache.assessment",
    )
}
fn provider(p: ProviderBasisSample, s: &SharedSettingsSnapshot) -> Result<(), ShellStateError> {
    let close = p
        .period_start_us
        .checked_add(p.period.duration_us())
        .and_then(|end| end.checked_add(s.candidate().max_cross_source_skew_us));
    ensure(
        p.identity.event_time_us == p.period_start_us
            && p.provider_period_revision.is_some_and(|n| n > 0)
            && matches!(
                p.record_kind,
                ProviderBasisRecordKind::ValueRevision
                    | ProviderBasisRecordKind::SameValueConfirmation
            )
            && p.is_new_value == (p.record_kind == ProviderBasisRecordKind::ValueRevision)
            && close.is_some_and(|close| {
                p.closed_at_confirmation == (p.identity.receive_time_us >= close)
            }),
        "reference.cache.provider_flags",
    )?;
    let expected = LimitationSet::from_codes(
        (!p.closed_at_confirmation).then_some(LimitationCode::ProvisionalProviderPeriod),
    );
    ensure(
        p.limitations == expected,
        "reference.cache.provider_limitations",
    )
}
