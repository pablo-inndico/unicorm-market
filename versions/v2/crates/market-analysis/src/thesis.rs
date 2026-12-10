//! Stateless descriptive mapping over the existing six-slot native admission.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::UnixMicros;

mod validity;
pub use validity::validate_descriptive_thesis;

/// Read existing native facts once; never fit, aggregate market data or perform I/O.
pub fn describe_thesis(
    input: Arc<AnalysisInputView>,
    context: &AnalysisReadContext,
) -> Result<DescriptiveThesis, InputReason> {
    let selected = admit_current(input, context)?;
    let result = assemble(selected, context.as_of_us);
    if result.requested_bytes > context.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    Ok(result)
}

// A superseded fact remains in its original native snapshot for audit, but
// cannot supply a current thesis. Apply the SAME rule at build and reuse.
fn admit_current(
    input: Arc<AnalysisInputView>,
    context: &AnalysisReadContext,
) -> Result<Arc<SelectedAnalysisFeatures>, InputReason> {
    let mut selected = crate::admit_analysis_inputs(input, context)?;
    for metric in &mut Arc::make_mut(&mut selected).metrics {
        if metric.reason == InputReason::None
            && let Some(source) = &metric.source
            && context
                .sources
                .iter()
                .any(|s| s.owner == source.current.owner && s.sequence != source.current.sequence)
        {
            metric.value = None;
            metric.reason = InputReason::OutOfOrder;
        }
    }
    Ok(selected)
}

fn sign(reading: &SelectedNativeMetric) -> Option<ThesisSign> {
    if reading.reason != InputReason::None {
        return None;
    }
    let x = reading.value.filter(|x| x.is_finite())?;
    Some(if x > 0. {
        ThesisSign::Positive
    } else if x < 0. {
        ThesisSign::Negative
    } else {
        ThesisSign::Zero
    })
}

fn assemble(selection: Arc<SelectedAnalysisFeatures>, at: UnixMicros) -> DescriptiveThesis {
    use ThesisAgreement::*;
    use ThesisSign::*;
    let settings = selection.input.settings.clone();
    let book_sign = sign(&selection.metrics[BaselineMetric::DepthImbalance as usize]);
    let flow_sign = sign(&selection.metrics[BaselineMetric::ExecutedImbalance as usize]);
    let agreement = match (book_sign, flow_sign) {
        (Some(Positive), Some(Positive)) => BidHeavyWithBuys,
        (Some(Negative), Some(Negative)) => AskHeavyWithSells,
        (Some(Zero), Some(_)) | (Some(_), Some(Zero)) => NoJointDirection,
        (Some(_), Some(_)) => Conflict,
        _ => Unavailable,
    };
    let profile_end = at.saturating_add(settings.operation_profile().policy.profile_expiry_us);
    let evidence = std::array::from_fn(|k| {
        let reading = &selection.metrics[k];
        let directional = matches!(
            BASELINE_METRICS[k],
            BaselineMetric::DepthImbalance | BaselineMetric::ExecutedImbalance
        );
        let relation = if reading.reason != InputReason::None {
            ThesisRelation::Unavailable
        } else if !directional {
            ThesisRelation::Context
        } else {
            match agreement {
                BidHeavyWithBuys | AskHeavyWithSells => ThesisRelation::Supporting,
                Conflict => ThesisRelation::Conflicting,
                NoJointDirection => ThesisRelation::NonDirectional,
                Unavailable => ThesisRelation::Independent,
            }
        };
        let expires_at_us = if reading.reason == InputReason::None {
            reading.source.as_ref().map(|s| {
                let freshness = if k < 4 {
                    settings.candidate().stale_after_us
                } else {
                    settings.candidate().futures_freshness_us
                };
                profile_end.min(s.received_at_us.saturating_add(freshness))
            })
        } else {
            None
        };
        ThesisEvidence {
            metric: BASELINE_METRICS[k],
            relation,
            reason: reading.reason,
            expires_at_us,
        }
    });
    let expires_at_us = evidence
        .iter()
        .filter_map(|e| e.expires_at_us)
        .fold(profile_end, UnixMicros::min);
    let state = if evidence.iter().any(|e| e.reason == InputReason::None) {
        AnalysisState::Advisory
    } else {
        AnalysisState::Unavailable
    };
    let requested_bytes = selection
        .requested_bytes
        .saturating_add(std::mem::size_of::<DescriptiveThesis>() + 16);
    DescriptiveThesis {
        schema_version: THESIS_SCHEMA_VERSION,
        policy_version: THESIS_POLICY_VERSION,
        horizon_us: settings.candidate().operation_horizon_us,
        settings,
        state,
        agreement,
        book_sign,
        flow_sign,
        evidence,
        selection,
        assessed_at_us: at,
        expires_at_us,
        requested_bytes,
    }
}
