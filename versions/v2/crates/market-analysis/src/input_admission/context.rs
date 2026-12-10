use super::*;
fn publication<'a>(
    input: &'a AnalysisInputView,
    c: &AnalysisReadContext,
) -> Result<(&'a ContextPublication, &'a Arc<SourceStamp>), InputReason> {
    let p = input.context.as_ref().ok_or(InputReason::MissingInput)?;
    same(&p.settings, input)?;
    let n = &p.snapshot;
    let s = p.source.as_ref().ok_or(InputReason::MissingProvenance)?;
    source(
        s,
        input,
        c,
        InputOwner::Context,
        input.settings.candidate().stale_after_us,
    )?;
    if let Some(proof) = &p.sampled {
        if s.current.route != SAMPLED_CONTEXT_ROUTE_V2 {
            return Err(InputReason::WrongSource);
        }
        proof.validate_identity(&p.settings, &p.snapshot, s.current.generation)?;
    } else if s.current.route == SAMPLED_CONTEXT_ROUTE_V2 {
        return Err(InputReason::MissingProvenance);
    }
    if n.source_revision != input.settings.revision()
        || n.source_fingerprint != input.settings.fingerprint()
    {
        return Err(InputReason::ForeignSettings);
    }
    if n.policy != input.settings.operation_profile().policy
        || n.cadence_us != n.policy.decision_cadence_us
    {
        return Err(InputReason::WrongScope);
    }
    if n.last_sample_index.is_none()
        || n.last_tick_us > s.calculated_at_us
        || s.calculated_at_us - n.last_tick_us >= n.cadence_us
        || s.calculated_at_us - s.received_at_us != n.latest_source_age_us
    {
        return Err(InputReason::MissingProvenance);
    }
    if !n.fast.valid_book {
        return Err(InputReason::InvalidBook);
    }
    let mid = n.fast.mid_price.ok_or(InputReason::MissingInput)?;
    if !mid.is_finite() || mid <= 0. {
        return Err(InputReason::InvalidBook);
    }
    region(p.region, Some(mid))?;
    Ok((p, s))
}
pub(super) fn reference(
    input: &AnalysisInputView,
    c: &AnalysisReadContext,
) -> (Option<f64>, InputReason) {
    match publication(input, c) {
        Ok((p, _)) => (p.snapshot.fast.mid_price, InputReason::None),
        Err(r) => (None, r),
    }
}
pub(super) fn read(
    input: &AnalysisInputView,
    c: &AnalysisReadContext,
    id: BaselineMetric,
) -> Result<SelectedNativeMetric, InputReason> {
    let (p, s) = publication(input, c)?;
    let n = &p.snapshot;
    let f = if id == BaselineMetric::SlowVolatility {
        &n.slow
    } else {
        &n.fast
    };
    let expected = if id == BaselineMetric::SlowVolatility {
        n.policy.slow_window_us
    } else {
        n.policy.fast_window_us
    };
    if f.window_us != expected {
        return Err(InputReason::WrongScope);
    }
    if !f.valid_book {
        return Err(InputReason::InvalidBook);
    }
    if f.latest_source_age_us != n.latest_source_age_us {
        return Err(InputReason::MissingProvenance);
    }
    let window = matches!(
        id,
        BaselineMetric::FastVolatility | BaselineMetric::SlowVolatility
    );
    if window {
        epoch(s)?;
        if let Some(proof) = &p.sampled {
            let bound = if id == BaselineMetric::SlowVolatility {
                &proof.slow
            } else {
                &proof.fast
            };
            bound.validate(
                f,
                n.cadence_us,
                n.last_sample_index.ok_or(InputReason::MissingProvenance)?,
            )?;
        }
        if !f.ready {
            return Err(InputReason::Warming);
        }
        if f.coverage_bps < 9000
            || f.sample_coverage_bps < 9000
            || f.coverage_bps > 10000
            || f.sample_coverage_bps > 10000
            || f.observations < 2
            || f.covered_duration_us > f.window_us
        {
            return Err(InputReason::IncompleteCoverage);
        }
    }
    let raw = match id {
        BaselineMetric::Spread => f.spread_bps,
        BaselineMetric::DepthImbalance => f.depth_imbalance,
        _ => f.realized_volatility_bps,
    };
    Ok(SelectedNativeMetric {
        contract: id.contract(),
        value: Some(value(raw, id)?),
        reason: InputReason::None,
        source: Some(s.clone()),
        scope: Some(NativeMetricScope {
            window_us: if window { f.window_us } else { 0 },
            quality_window_us: f.window_us,
            region: p.region,
            previous_sequence: None,
            temporal_coverage_bps: f.coverage_bps,
            sample_coverage_bps: f.sample_coverage_bps,
        }),
    })
}

pub(super) fn admitted_source<'a>(
    input: &'a AnalysisInputView,
    c: &AnalysisReadContext,
) -> Option<&'a Arc<SourceStamp>> {
    publication(input, c).ok().map(|(_, s)| s)
}
