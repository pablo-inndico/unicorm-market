//! Pure explanation mapping over already calculated, qualified evidence.
use std::sync::Arc;
use v2_analysis_contracts::*;
mod guard;
pub use guard::validate_explanation;

pub fn explain_analysis(
    input: Arc<AnalysisInputView>,
    thesis: Option<&Arc<DescriptiveThesis>>,
    opportunity: Option<&Arc<OpportunitySnapshot>>,
    manifest: Option<&ModelManifest>,
    original: Option<&Arc<NativeFeatureVector>>,
    c: &AnalysisReadContext,
) -> Result<ExplanationSnapshot, InputReason> {
    guard::common(&input, c)?;
    let (thesis, thesis_reason) = match thesis {
        Some(t) => match crate::validate_descriptive_thesis(t, &input, c) {
            Ok(()) => (Some(t.clone()), thesis_failure(t)),
            Err(e) => (None, e.reason),
        },
        None => (None, InputReason::MissingInput),
    };
    let (opportunity, opportunity_reason) = match opportunity {
        Some(o) => match guard::opportunity(o, &input, thesis.as_deref(), manifest, original, c) {
            Ok(()) => (Some(o.clone()), o.reason()),
            Err(reason) => (None, reason),
        },
        None => (None, InputReason::MissingInput),
    };
    let requested_bytes = guard::bytes(&input, thesis.as_deref(), opportunity.as_deref())?;
    if requested_bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    let rows = map_rows(thesis.as_deref(), opportunity.as_deref(), thesis_reason);
    let (thesis_code, thesis_text) = thesis
        .as_ref()
        .and_then(|t| match t.agreement {
            ThesisAgreement::BidHeavyWithBuys | ThesisAgreement::AskHeavyWithSells => {
                Some(explanation_relation(ThesisRelation::Supporting))
            }
            ThesisAgreement::Conflict => Some(explanation_relation(ThesisRelation::Conflicting)),
            ThesisAgreement::NoJointDirection => {
                Some(explanation_relation(ThesisRelation::NonDirectional))
            }
            _ => None,
        })
        .unwrap_or_else(|| explanation_reason(thesis_reason));
    let (opportunity_code, opportunity_text) = if opportunity_reason == InputReason::None {
        (
            "TERMINAL_RANGE_AVAILABLE",
            "Horizon-specific terminal quantiles are available; this is not execution approval.",
        )
    } else {
        explanation_reason(opportunity_reason)
    };
    let expires_at_us = thesis
        .as_ref()
        .map(|t| t.expires_at_us)
        .into_iter()
        .chain(opportunity.as_ref().and_then(|o| o.expires_at_us()))
        .min();
    Ok(ExplanationSnapshot {
        schema_version: EXPLANATION_SCHEMA_VERSION,
        settings: c.settings.clone(),
        input,
        thesis_state: thesis
            .as_ref()
            .map_or(AnalysisState::Unavailable, |t| t.state),
        opportunity_state: opportunity
            .as_ref()
            .map_or(AnalysisState::Unavailable, |o| o.state()),
        agreement: thesis.as_ref().map(|t| t.agreement),
        thesis_reason,
        opportunity_reason,
        thesis_code,
        thesis_text,
        opportunity_code,
        opportunity_text,
        dominant_reason: if opportunity_reason != InputReason::None {
            opportunity_reason
        } else {
            thesis_reason
        },
        rows,
        assessed_at_us: c.as_of_us,
        expires_at_us,
        requested_bytes,
        thesis,
        opportunity,
    })
}
fn thesis_failure(t: &DescriptiveThesis) -> InputReason {
    if t.agreement == ThesisAgreement::Unavailable {
        [t.evidence[1].reason, t.evidence[4].reason]
            .into_iter()
            .find(|r| *r != InputReason::None)
            .unwrap_or(InputReason::MissingInput)
    } else {
        InputReason::None
    }
}
fn map_rows(
    t: Option<&DescriptiveThesis>,
    o: Option<&OpportunitySnapshot>,
    missing: InputReason,
) -> [ExplanationRow; 6] {
    let vector = o.and_then(|o| o.analysis()).and_then(|a| a.inputs.as_ref());
    std::array::from_fn(|k| {
        let model_input =
            vector.is_some_and(|v| v.schema.fields.iter().any(|f| f.id == BASELINE_METRICS[k]));
        let (relation, reason, label) = if let Some(t) = t {
            let r = t.evidence[k];
            (
                r.relation,
                r.reason,
                if r.reason == InputReason::None {
                    explanation_relation(r.relation)
                } else {
                    explanation_reason(r.reason)
                },
            )
        } else if model_input {
            (
                ThesisRelation::Context,
                InputReason::None,
                (
                    "MODEL_INPUT",
                    "This is an input of the referenced model, not a directional contribution.",
                ),
            )
        } else {
            (
                ThesisRelation::Unavailable,
                missing,
                explanation_reason(missing),
            )
        };
        ExplanationRow {
            metric: BASELINE_METRICS[k],
            relation,
            reason,
            code: label.0,
            text: label.1,
            model_input,
        }
    })
}
