//! Output-to-input identity checks; market calculations remain with their owners.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
pub(super) fn validate_inputs(
    v: &NativeFeatureVector,
    s: &SharedSettingsSnapshot,
    model: &ModelIdentity,
    at: UnixMicros,
) -> Result<(), InputReason> {
    let selected = &v.selection;
    if selected.input.schema_version != 1
        || selected.input.measurement_schema_version
            != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if !Arc::ptr_eq(&selected.input.settings, s) {
        return Err(InputReason::ForeignSettings);
    }
    if v.as_of_us > at
        || selected.assessed_at_us > v.as_of_us
        || selected.input.assessed_at_us > selected.assessed_at_us
    {
        return Err(InputReason::FutureInput);
    }
    if v.schema != model.features || v.values.len() != model.kind.scalar_count() {
        return Err(InputReason::WrongDefinition);
    }
    if selected.reference_reason != InputReason::None {
        return Err(selected.reference_reason);
    }
    if selected.midpoint.is_none_or(|m| !m.is_finite() || m <= 0.) {
        return Err(InputReason::InvalidBook);
    }
    let cp = selected
        .input
        .context
        .as_ref()
        .ok_or(InputReason::MissingInput)?;
    if !Arc::ptr_eq(&cp.settings, s) {
        return Err(InputReason::ForeignSettings);
    }
    let reference = cp.source.as_ref().ok_or(InputReason::MissingProvenance)?;
    valid_source(reference, at, s.candidate().stale_after_us)?;
    for (field, &value) in v.schema.fields.iter().zip(&v.values) {
        let reading = &selected.metrics[field.id as usize];
        if reading.contract != *field {
            return Err(InputReason::WrongDefinition);
        }
        if reading.reason != InputReason::None {
            return Err(reading.reason);
        }
        if !value.is_finite() {
            return Err(InputReason::NonFinite);
        }
        if reading.value != Some(value) {
            return Err(InputReason::WrongDefinition);
        }
        let (source, budget) = match field.id {
            BaselineMetric::ExecutedImbalance | BaselineMetric::LiquidityPairChange => {
                let p = selected
                    .input
                    .evidence
                    .as_ref()
                    .ok_or(InputReason::MissingInput)?;
                if !Arc::ptr_eq(&p.settings, s) {
                    return Err(InputReason::ForeignSettings);
                }
                let l = if field.id == BaselineMetric::ExecutedImbalance {
                    &p.executed
                } else {
                    &p.liquidity
                };
                (
                    &l.as_ref().ok_or(InputReason::MissingProvenance)?.current,
                    s.candidate().futures_freshness_us,
                )
            }
            _ => (reference, s.candidate().stale_after_us),
        };
        if !reading
            .source
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, source))
        {
            return Err(InputReason::MissingProvenance);
        }
        valid_source(source, at, budget)?;
    }
    Ok(())
}
fn valid_source(s: &SourceStamp, at: UnixMicros, budget: u64) -> Result<(), InputReason> {
    if !s.current.valid
        || s.current.sequence == 0
        || s.current.generation == 0
        || s.publication_revision == 0
    {
        return Err(InputReason::MissingProvenance);
    }
    if s.event_at_us > s.calculated_at_us
        || s.received_at_us > s.calculated_at_us
        || s.calculated_at_us > s.published_at_us
        || s.published_at_us > at
    {
        return Err(InputReason::FutureInput);
    }
    if at - s.received_at_us > budget {
        return Err(InputReason::Stale);
    }
    Ok(())
}
