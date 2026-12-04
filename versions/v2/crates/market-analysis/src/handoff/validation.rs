//! Root/section/clock checks share accepted downstream validators; no formulas.
use super::*;
pub(super) fn check(
    r: &AnalysisHandoffRequest,
    model: Option<&ModelManifest>,
    vector: Option<&Arc<NativeFeatureVector>>,
    c: &AnalysisReadContext,
) -> Result<(Option<UnixMicros>, usize), InputReason> {
    if r.schema_version != ANALYSIS_HANDOFF_SCHEMA_VERSION {
        return Err(InputReason::UnsupportedSchema);
    }
    let s = &r.source;
    let e = &s.explanation;
    if !Arc::ptr_eq(&s.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if !Arc::ptr_eq(&s.input, &e.input)
        || !Arc::ptr_eq(&s.thesis.selection.input, &s.input)
        || !e.thesis.as_ref().is_some_and(|t| Arc::ptr_eq(t, &s.thesis))
        || !e
            .opportunity
            .as_ref()
            .is_some_and(|o| Arc::ptr_eq(o, &s.opportunity))
    {
        return Err(InputReason::MissingProvenance);
    }
    if s.assessed_at_us > c.as_of_us
        || s.assessed_at_us < e.assessed_at_us
        || r.payoff.assessed_at_us() > c.as_of_us
    {
        return Err(InputReason::FutureInput);
    }
    crate::validate_explanation(e, &s.input, model, vector, c)?;
    r.payoff.validate(r.payoff.intent(), c)?;
    if let Some(i) = r.payoff.intent()
        && !Arc::ptr_eq(&i.request().input, &s.input)
    {
        return Err(InputReason::MissingProvenance);
    }
    // Explanation ownership is recomputed by its accepted validator above. Root
    // fields outside that graph are rejected before trusting its verified counter.
    let source_bytes = e
        .requested_bytes
        .checked_add(std::mem::size_of::<AnalysisComposition>() + 16)
        .ok_or(InputReason::Capacity)?;
    if source_bytes != s.requested_bytes {
        return Err(InputReason::WrongDefinition);
    }
    let bytes = source_bytes
        .checked_add(r.payoff.requested_bytes())
        .and_then(|n| {
            n.checked_add(
                std::mem::size_of::<AnalysisHandoffRequest>()
                    + std::mem::size_of::<AnalysisHandoffSnapshot>()
                    + 32
                    + 4096,
            )
        })
        .ok_or(InputReason::Capacity)?;
    if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    let expiry = match (
        e.expires_at_us,
        r.payoff.intent().map(|i| i.expires_at_us()),
    ) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    if expiry.is_some_and(|t| c.as_of_us > t) {
        return Err(InputReason::Stale);
    }
    Ok((expiry, bytes))
}
