//! Required model slots selected from admitted native readings, with no conversion.
use std::sync::Arc;
use v2_analysis_contracts::*;
/// B0 still requires a usable reference; B1/C1 require exactly their frozen fields.
pub fn select_baseline_features(
    selection: Arc<SelectedAnalysisFeatures>,
    schema: &FeatureSchema,
    c: &AnalysisReadContext,
) -> Result<NativeFeatureVector, InputReason> {
    schema.validate(&selection.input.settings)?;
    if !Arc::ptr_eq(&selection.input.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if c.as_of_us < selection.assessed_at_us {
        return Err(InputReason::FutureInput);
    }
    if c.sources.len() > 3
        || c.sources
            .iter()
            .enumerate()
            .any(|(k, s)| c.sources[..k].iter().any(|p| p.owner == s.owner))
    {
        return Err(InputReason::WrongSource);
    }
    let reference = selection
        .input
        .context
        .as_ref()
        .and_then(|p| p.source.as_ref())
        .ok_or(InputReason::MissingProvenance)?;
    crate::input_admission::source(
        reference,
        &selection.input,
        c,
        InputOwner::Context,
        c.settings.candidate().stale_after_us,
    )?;

    if selection.reference_reason != InputReason::None {
        return Err(selection.reference_reason);
    }
    if selection.midpoint.is_none_or(|m| !m.is_finite() || m <= 0.) {
        return Err(InputReason::InvalidBook);
    }
    let mut values = Vec::with_capacity(schema.fields.len());
    for contract in &schema.fields {
        let reading = &selection.metrics[contract.id as usize];
        if reading.contract != *contract {
            return Err(InputReason::WrongDefinition);
        }
        if reading.reason != InputReason::None {
            return Err(reading.reason);
        }
        let source = reading
            .source
            .as_ref()
            .ok_or(InputReason::MissingProvenance)?;
        let owner = match contract.id {
            BaselineMetric::ExecutedImbalance => InputOwner::ExecutedFlow,
            BaselineMetric::LiquidityPairChange => InputOwner::Liquidity,
            _ => InputOwner::Context,
        };
        let budget = if owner == InputOwner::Context {
            c.settings.candidate().stale_after_us
        } else {
            c.settings.candidate().futures_freshness_us
        };
        crate::input_admission::source(source, &selection.input, c, owner, budget)?;
        let value = reading.value.ok_or(InputReason::MissingInput)?;
        if !value.is_finite() {
            return Err(InputReason::NonFinite);
        }
        values.push(value);
    }
    let mut earliest = reference.received_at_us;
    let mut latest = earliest;
    for field in &schema.fields {
        let at = selection.metrics[field.id as usize]
            .source
            .as_ref()
            .ok_or(InputReason::MissingProvenance)?
            .received_at_us;
        earliest = earliest.min(at);
        latest = latest.max(at);
    }
    if latest - earliest > c.settings.candidate().max_cross_source_skew_us {
        return Err(InputReason::SkewExceeded);
    }
    Ok(NativeFeatureVector {
        selection,
        schema: schema.clone(),
        values,
        as_of_us: c.as_of_us,
    })
}
