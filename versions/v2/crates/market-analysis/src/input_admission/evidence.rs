use super::*;
use v2_runtime_core::{
    EVIDENCE_QUALITY_SCHEMA_VERSION, EvidenceAuthority, EvidenceFamily, EvidenceLifecycle,
};
pub(super) fn read(
    input: &AnalysisInputView,
    c: &AnalysisReadContext,
    id: BaselineMetric,
) -> Result<SelectedNativeMetric, InputReason> {
    let p = input.evidence.as_ref().ok_or(InputReason::MissingInput)?;
    same(&p.settings, input)?;
    let n = &p.snapshot;
    if n.schema_version != BASELINE_NATIVE_EVIDENCE_SCHEMA_VERSION
        || n.measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if n.source_revision != input.settings.revision()
        || n.source_fingerprint != input.settings.fingerprint()
        || n.evidence_set_version != input.settings.candidate().evidence_set_version
    {
        return Err(InputReason::ForeignSettings);
    }
    let (f, lineage, owner, name, family) = if id == BaselineMetric::ExecutedImbalance {
        (
            &n.executed_flow,
            &p.executed,
            InputOwner::ExecutedFlow,
            "buy_sell_imbalance",
            EvidenceFamily::ExecutedFlow,
        )
    } else {
        (
            &n.liquidity,
            &p.liquidity,
            InputOwner::Liquidity,
            "multi_level_ofi_quote",
            EvidenceFamily::LiquidityDynamics,
        )
    };
    let l = lineage.as_ref().ok_or(InputReason::MissingProvenance)?;
    let s = &l.current;
    source(
        s,
        input,
        c,
        owner,
        input.settings.candidate().futures_freshness_us,
    )?;
    if s.current.route != f.source
        || s.calculated_at_us != n.generated_at_us
        || s.publication_revision != n.revision
        || s.event_at_us != f.event_time_us
        || s.received_at_us != f.receive_time_us
        || s.calculated_at_us - s.received_at_us != f.freshness_us
        || f.quality.freshness_us != f.freshness_us
    {
        return Err(InputReason::MissingProvenance);
    }
    let pair_scope = owner == InputOwner::Liquidity && l.window_us == 0;
    if !pair_scope && l.window_us != input.settings.operation_profile().policy.fast_window_us {
        return Err(InputReason::WrongScope);
    }
    if f.family != family || f.definition_version != id.contract().definition_version {
        return Err(InputReason::WrongDefinition);
    }
    if f.quality.schema_version != EVIDENCE_QUALITY_SCHEMA_VERSION {
        return Err(InputReason::UnsupportedSchema);
    }
    if !f.quality.sequence_continuous || f.quality.loss_count != 0 {
        return Err(InputReason::Discontinuous);
    }
    epoch(s)?;
    match f.authority {
        EvidenceAuthority::Authoritative => {}
        EvidenceAuthority::Warming if pair_scope => {}
        EvidenceAuthority::Warming => return Err(InputReason::Warming),
        EvidenceAuthority::Stale => return Err(InputReason::Stale),
        EvidenceAuthority::Partial => return Err(InputReason::IncompleteCoverage),
        _ => return Err(InputReason::MissingInput),
    }
    if !matches!(
        f.lifecycle,
        EvidenceLifecycle::QualityVerified | EvidenceLifecycle::ValidatedForResearch
    ) || (!pair_scope && !f.quality.warmup_complete)
    {
        return Err(InputReason::Warming);
    }
    if f.quality.source_limited {
        return Err(InputReason::SourceLimited);
    }
    if [
        if pair_scope {
            f.quality.rank_coverage_bps
        } else {
            f.quality.temporal_coverage_bps
        },
        f.quality.sample_coverage_bps,
        f.quality.rank_coverage_bps,
        if pair_scope {
            f.quality.rank_coverage_bps
        } else {
            f.coverage_bps
        },
    ]
    .into_iter()
    .any(|x| !(9000..=10000).contains(&x))
    {
        return Err(InputReason::IncompleteCoverage);
    }
    if f.quality
        .cross_source_skew_us
        .is_some_and(|x| x > input.settings.candidate().max_cross_source_skew_us)
    {
        return Err(InputReason::SkewExceeded);
    }
    if let Some(context) = super::context::admitted_source(input, c) {
        if context.received_at_us.abs_diff(s.received_at_us)
            > input.settings.candidate().max_cross_source_skew_us
        {
            return Err(InputReason::SkewExceeded);
        }
    }
    let previous_sequence = if owner == InputOwner::Liquidity {
        region(l.region, None)?;
        let prev = l.previous.as_ref().ok_or(InputReason::MissingProvenance)?;
        if prev.current.sequence == 0
            || prev.publication_revision == 0
            || prev.current.generation == 0
        {
            return Err(InputReason::MissingProvenance);
        }
        if prev.event_at_us > prev.calculated_at_us
            || prev.received_at_us > prev.calculated_at_us
            || prev.calculated_at_us > prev.published_at_us
        {
            return Err(InputReason::FutureInput);
        }
        if prev.current.generation != s.current.generation {
            return Err(InputReason::GenerationChanged);
        }
        if prev.current.owner != owner
            || prev.current.instrument != s.current.instrument
            || prev.current.route != s.current.route
            || !prev.current.valid
        {
            return Err(InputReason::WrongSource);
        }
        if prev.current.sequence >= s.current.sequence
            || prev.received_at_us > s.received_at_us
            || prev.event_at_us > s.event_at_us
            || prev.published_at_us > s.calculated_at_us
        {
            return Err(InputReason::OutOfOrder);
        }
        Some(prev.current.sequence)
    } else {
        None
    };
    let mut matches = f.metrics.iter().filter(|m| m.name == name);
    let metric = matches.next().ok_or(InputReason::MissingInput)?;
    if matches.next().is_some() {
        return Err(InputReason::WrongDefinition);
    }
    if metric.unit != id.contract().unit {
        return Err(InputReason::WrongUnit);
    }
    Ok(SelectedNativeMetric {
        contract: id.contract(),
        value: Some(value(metric.value, id)?),
        reason: InputReason::None,
        source: Some(s.clone()),
        scope: Some(NativeMetricScope {
            window_us: if owner == InputOwner::Liquidity {
                0
            } else {
                l.window_us
            },
            quality_window_us: if pair_scope {
                input.settings.operation_profile().policy.fast_window_us
            } else {
                l.window_us
            },
            region: l.region,
            previous_sequence,
            temporal_coverage_bps: f.quality.temporal_coverage_bps,
            sample_coverage_bps: f.quality.sample_coverage_bps,
        }),
    })
}
