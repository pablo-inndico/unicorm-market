//! Reuse checks at the publication boundary; no mutation or market recomputation.
use super::*;

/// Reject changed authority or mapping; callers rebuild a separate fresh snapshot.
/// Current watermarks must be supplied by owners, never copied from this result.
pub fn validate_descriptive_thesis(
    result: &DescriptiveThesis,
    original: &Arc<AnalysisInputView>,
    context: &AnalysisReadContext,
) -> Result<(), ThesisInvalidation> {
    let fail = |reason| ThesisInvalidation {
        metric: None,
        reason,
    };
    if !Arc::ptr_eq(&result.settings, &context.settings)
        || !Arc::ptr_eq(&result.selection.input.settings, &context.settings)
    {
        return Err(fail(InputReason::ForeignSettings));
    }
    if !Arc::ptr_eq(&result.selection.input, original) {
        return Err(fail(InputReason::MissingProvenance));
    }
    if result.schema_version != THESIS_SCHEMA_VERSION
        || result.policy_version != THESIS_POLICY_VERSION
    {
        return Err(fail(InputReason::UnsupportedSchema));
    }
    if result.horizon_us != context.settings.candidate().operation_horizon_us {
        return Err(fail(InputReason::WrongHorizon));
    }
    if result.assessed_at_us > context.as_of_us
        || result.selection.assessed_at_us != result.assessed_at_us
    {
        return Err(fail(InputReason::FutureInput));
    }
    if context.as_of_us > result.expires_at_us {
        return Err(fail(InputReason::Stale));
    }
    // Re-admit only the SAME bounded immutable native facts against current authority.
    // This is input validation, not re-running their owners' market calculations.
    let selected = admit_current(original.clone(), context).map_err(fail)?;
    for (k, old) in result.selection.metrics.iter().enumerate() {
        let invalid = |reason| ThesisInvalidation {
            metric: Some(BASELINE_METRICS[k]),
            reason,
        };
        let current = &selected.metrics[k];
        if old.reason == InputReason::None && current.reason != InputReason::None {
            return Err(invalid(current.reason));
        }
        let same_source = match (&old.source, &current.source) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if old.contract != current.contract
            || old.reason != current.reason
            || old.value != current.value
            || old.scope != current.scope
            || !same_source
        {
            return Err(invalid(InputReason::WrongDefinition));
        }
    }
    let expected = assemble(selected, result.assessed_at_us);
    if expected.agreement != result.agreement
        || expected.book_sign != result.book_sign
        || expected.flow_sign != result.flow_sign
        || expected.state != result.state
        || expected.evidence != result.evidence
        || expected.expires_at_us != result.expires_at_us
        || expected.requested_bytes != result.requested_bytes
        || expected.selection.midpoint != result.selection.midpoint
        || expected.selection.reference_reason != result.selection.reference_reason
    {
        return Err(fail(InputReason::WrongDefinition));
    }
    if result.requested_bytes > context.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(fail(InputReason::Capacity));
    }
    Ok(())
}
