use std::sync::Arc;
use v2_analysis_contracts::*;
/// Existing-lane default: no production model may be selected before6.5 admission.
pub fn compose_unadmitted(
    input: Arc<AnalysisInputView>,
    c: &AnalysisReadContext,
) -> Result<Arc<AnalysisComposition>, InputReason> {
    let thesis = Arc::new(crate::describe_thesis(input.clone(), c)?);
    let opportunity = Arc::new(OpportunitySnapshot::unavailable(
        c,
        InputReason::NotAdmitted,
    )?);
    let explanation = Arc::new(crate::explain_analysis(
        input.clone(),
        Some(&thesis),
        Some(&opportunity),
        None,
        None,
        c,
    )?);
    let bytes = explanation
        .requested_bytes
        .saturating_add(std::mem::size_of::<AnalysisComposition>() + 16);
    if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    Ok(Arc::new(AnalysisComposition {
        settings: c.settings.clone(),
        input,
        thesis,
        opportunity,
        explanation,
        assessed_at_us: c.as_of_us,
        requested_bytes: bytes,
        model: None,
    }))
}
