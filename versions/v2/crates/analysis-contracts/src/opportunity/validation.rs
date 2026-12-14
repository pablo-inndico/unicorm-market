//! Same qualification at construction/reuse; upstream calculations remain owned.
use super::*;

pub(super) fn forecast(
    source: &AnalysisSnapshot,
    manifest: Option<&ModelManifest>,
    original: Option<&Arc<NativeFeatureVector>>,
    c: &AnalysisReadContext,
) -> Result<(UnixMicros, UnixMicros, usize), InputReason> {
    if !Arc::ptr_eq(&source.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if source.state != AnalysisState::Available {
        return Err(if source.reason != InputReason::None {
            source.reason
        } else {
            match source.state {
                AnalysisState::Stale => InputReason::Stale,
                AnalysisState::Warming => InputReason::Warming,
                AnalysisState::Advisory | AnalysisState::Disabled => InputReason::NotAdmitted,
                _ => InputReason::WrongModel,
            }
        });
    }
    let model = manifest.ok_or(InputReason::MissingArtifact)?;
    // Reject a different elapsed-time model before any range interpretation.
    model.validate(&c.settings, source.assessed_at_us)?;
    let vector = source.inputs.as_ref().ok_or(InputReason::MissingInput)?;
    let bytes = memory::available(source).ok_or(InputReason::Capacity)?;
    if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    source.validate(Some(model), original, &c.settings, c.as_of_us)?;
    // Calibration/admission must precede the origin, not just delayed execution.
    model.validate(&c.settings, vector.as_of_us)?;
    vector.validate_for_model(&model.identity, &c.settings, c.as_of_us)?;
    if c.sources.len() > 3
        || c.sources
            .iter()
            .enumerate()
            .any(|(k, s)| c.sources[..k].iter().any(|p| p.owner == s.owner))
    {
        return Err(InputReason::WrongSource);
    }
    let reference = vector
        .selection
        .input
        .context
        .as_ref()
        .and_then(|p| p.source.as_ref())
        .ok_or(InputReason::MissingProvenance)?;
    current(reference, InputOwner::Context, source.expires_at_us, c)?;
    for field in &vector.schema.fields {
        let stamp = vector.selection.metrics[field.id as usize]
            .source
            .as_ref()
            .ok_or(InputReason::MissingProvenance)?;
        let owner = match field.id {
            BaselineMetric::ExecutedImbalance => InputOwner::ExecutedFlow,
            BaselineMetric::LiquidityPairChange => InputOwner::Liquidity,
            _ => InputOwner::Context,
        };
        current(stamp, owner, source.expires_at_us, c)?;
    }
    let origin = vector.as_of_us;
    let outcome = origin
        .checked_add(model.identity.horizon_us)
        .ok_or(InputReason::OutOfRange)?;
    if c.as_of_us >= outcome || source.expires_at_us > outcome {
        return Err(InputReason::Stale);
    }
    Ok((origin, outcome, bytes))
}

fn current(
    stamp: &SourceStamp,
    owner: InputOwner,
    expiry: UnixMicros,
    c: &AnalysisReadContext,
) -> Result<(), InputReason> {
    let actual = c
        .sources
        .iter()
        .find(|s| s.owner == owner)
        .ok_or(InputReason::MissingProvenance)?;
    let claimed = &stamp.current;
    if claimed.owner != owner
        || !claimed.valid
        || !actual.valid
        || claimed.instrument != c.settings.pair().as_str()
        || actual.instrument != claimed.instrument
        || claimed.route.is_empty()
        || claimed.route.len() > 256
        || actual.route != claimed.route
    {
        return Err(InputReason::WrongSource);
    }
    if claimed.generation != actual.generation {
        return Err(InputReason::GenerationChanged);
    }
    if claimed.sequence != actual.sequence {
        return Err(InputReason::OutOfOrder);
    }
    let age = if owner == InputOwner::Context {
        c.settings.candidate().stale_after_us
    } else {
        c.settings.candidate().futures_freshness_us
    };
    let limit = stamp
        .received_at_us
        .checked_add(age)
        .ok_or(InputReason::OutOfRange)?;
    if expiry > limit {
        return Err(InputReason::Stale);
    }
    Ok(())
}
