use std::sync::Arc;
use v2_analysis_contracts::*;
/// Compose from one pinned immutable model. SHADOW models remain NotAdmitted.
pub fn compose_with_model(
    input: Arc<AnalysisInputView>,
    c: &AnalysisReadContext,
    model: Option<Arc<dyn PinnedModel>>,
) -> Result<Arc<AnalysisComposition>, InputReason> {
    let Some(model) = model else {
        return crate::compose_unadmitted(input, c);
    };
    if !Arc::ptr_eq(model.settings(), &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    let thesis = Arc::new(crate::describe_thesis(input.clone(), c)?);
    let vector = crate::select_baseline_features(
        thesis.selection.clone(),
        &model.manifest().identity.features,
        c,
    )
    .map(Arc::new);
    // The admitted procedure was evaluated on the common six-input cohort,
    // including origins where its active instance used the B0 fallback.
    let vector = if model
        .manifest()
        .admission
        .as_ref()
        .is_some_and(|a| a.disposition == StudyDisposition::ProcedureAccepted)
        && model.manifest().identity.kind != BaselineModel::C1
    {
        crate::select_baseline_features(thesis.selection.clone(), &FeatureSchema::c1(), c)
            .and_then(|_| vector)
    } else {
        vector
    };
    let (opportunity, vector) = match vector {
        Ok(v) => {
            let o = match model.estimate(&v, c.as_of_us) {
                Ok(a) => OpportunitySnapshot::from_analysis(
                    Some(&Arc::new(a)),
                    ForecastHorizon::ElapsedTime {
                        duration_us: c.settings.candidate().operation_horizon_us,
                    },
                    Some(model.manifest()),
                    Some(&v),
                    c,
                )?,
                Err(e) => OpportunitySnapshot::unavailable(c, e)?,
            };
            (o, Some(v))
        }
        Err(e) => (OpportunitySnapshot::unavailable(c, e)?, None),
    };
    let opportunity = Arc::new(opportunity);
    let explanation = Arc::new(crate::explain_analysis(
        input.clone(),
        Some(&thesis),
        Some(&opportunity),
        Some(model.manifest()),
        vector.as_ref(),
        c,
    )?);
    let bytes = explanation
        .requested_bytes
        .saturating_add(model.requested_bytes().ok_or(InputReason::Capacity)?)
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
        model: Some(model),
    }))
}
