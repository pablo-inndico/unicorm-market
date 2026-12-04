use super::*;
pub(super) fn common(
    input: &Arc<AnalysisInputView>,
    c: &AnalysisReadContext,
) -> Result<(), InputReason> {
    if !Arc::ptr_eq(&input.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if input.schema_version != 1
        || input.measurement_schema_version != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if input.assessed_at_us > c.as_of_us {
        return Err(InputReason::FutureInput);
    }
    if bytes(input, None, None)? > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    Ok(())
}
pub(super) fn bytes(
    input: &Arc<AnalysisInputView>,
    t: Option<&DescriptiveThesis>,
    o: Option<&OpportunitySnapshot>,
) -> Result<usize, InputReason> {
    let base = input.requested_owned_bytes().ok_or(InputReason::Capacity)?;
    let mut n = base.saturating_add(
        std::mem::size_of::<ExplanationSnapshot>() + 16 + EXPLANATION_SCRATCH_BYTES,
    );
    if let Some(t) = t {
        n = n.saturating_add(t.requested_bytes.saturating_sub(base));
    }
    if let Some(o) = o {
        let shared = if o.analysis().is_some() {
            base
        } else {
            input
                .settings
                .requested_allocation_bytes()
                .ok_or(InputReason::Capacity)?
                .saturating_add(16)
        };
        n = n.saturating_add(o.requested_bytes().saturating_sub(shared));
    }
    Ok(n)
}
pub(super) fn opportunity(
    o: &OpportunitySnapshot,
    input: &Arc<AnalysisInputView>,
    t: Option<&DescriptiveThesis>,
    model: Option<&ModelManifest>,
    original: Option<&Arc<NativeFeatureVector>>,
    c: &AnalysisReadContext,
) -> Result<(), InputReason> {
    o.validate(model, original, c)?;
    if let Some(v) = o.analysis().and_then(|a| a.inputs.as_ref()) {
        if !Arc::ptr_eq(&v.selection.input, input) {
            return Err(InputReason::MissingProvenance);
        }
        if let Some(t) = t {
            for field in &v.schema.fields {
                let a = &v.selection.metrics[field.id as usize];
                let b = &t.selection.metrics[field.id as usize];
                if a.contract != b.contract
                    || a.value != b.value
                    || a.reason != b.reason
                    || a.scope != b.scope
                    || !a
                        .source
                        .as_ref()
                        .zip(b.source.as_ref())
                        .is_some_and(|(x, y)| Arc::ptr_eq(x, y))
                {
                    return Err(InputReason::WrongDefinition);
                }
            }
        }
    }
    Ok(())
}
pub fn validate_explanation(
    e: &ExplanationSnapshot,
    original_input: &Arc<AnalysisInputView>,
    model: Option<&ModelManifest>,
    original: Option<&Arc<NativeFeatureVector>>,
    c: &AnalysisReadContext,
) -> Result<(), InputReason> {
    if !Arc::ptr_eq(&e.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if !Arc::ptr_eq(&e.input, original_input) {
        return Err(InputReason::MissingProvenance);
    }
    common(original_input, c)?;
    if e.schema_version != EXPLANATION_SCHEMA_VERSION {
        return Err(InputReason::UnsupportedSchema);
    }
    if e.assessed_at_us > c.as_of_us
        || e.assessed_at_us < original_input.assessed_at_us
        || e.thesis
            .as_ref()
            .is_some_and(|t| t.assessed_at_us > e.assessed_at_us)
        || e.opportunity
            .as_ref()
            .is_some_and(|o| o.assessed_at_us() > e.assessed_at_us)
    {
        return Err(InputReason::FutureInput);
    }
    if e.expires_at_us.is_some_and(|t| c.as_of_us > t) {
        return Err(InputReason::Stale);
    }
    if let Some(t) = &e.thesis {
        crate::validate_descriptive_thesis(t, original_input, c).map_err(|e| e.reason)?;
        if e.thesis_reason != thesis_failure(t) {
            return Err(InputReason::WrongDefinition);
        }
    } else if e.thesis_reason == InputReason::None {
        return Err(InputReason::WrongDefinition);
    }
    if let Some(o) = &e.opportunity {
        opportunity(o, original_input, e.thesis.as_deref(), model, original, c)?;
        if e.opportunity_reason != o.reason() {
            return Err(InputReason::WrongDefinition);
        }
    } else if e.opportunity_reason == InputReason::None {
        return Err(InputReason::WrongDefinition);
    }
    let rows = map_rows(
        e.thesis.as_deref(),
        e.opportunity.as_deref(),
        e.thesis_reason,
    );
    let expected = explain_analysis(
        original_input.clone(),
        e.thesis.as_ref(),
        e.opportunity.as_ref(),
        model,
        original,
        c,
    )?;
    // Failed candidates are intentionally not retained. Their immutable failure
    // reason remains a diagnostic fact; there is no numeric authority to restore.
    let (tcode, ttext) = if e.thesis.is_some() {
        (expected.thesis_code, expected.thesis_text)
    } else {
        explanation_reason(e.thesis_reason)
    };
    let (ocode, otext) = if e.opportunity.is_some() {
        (expected.opportunity_code, expected.opportunity_text)
    } else {
        explanation_reason(e.opportunity_reason)
    };
    if rows != e.rows
        || e.thesis_state != expected.thesis_state
        || e.opportunity_state != expected.opportunity_state
        || e.agreement != expected.agreement
        || e.thesis_code != tcode
        || e.thesis_text != ttext
        || e.opportunity_code != ocode
        || e.opportunity_text != otext
        || e.expires_at_us != expected.expires_at_us
        || e.requested_bytes != expected.requested_bytes
        || e.dominant_reason
            != if e.opportunity_reason != InputReason::None {
                e.opportunity_reason
            } else {
                e.thesis_reason
            }
    {
        return Err(InputReason::WrongDefinition);
    }
    if e.requested_bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    Ok(())
}
