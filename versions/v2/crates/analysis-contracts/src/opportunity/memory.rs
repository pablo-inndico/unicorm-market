//! Full unique Settings/native leases, vector/result metadata and bounded scratch.
use super::*;
use std::mem::size_of;

fn schema(schema: &FeatureSchema) -> Option<usize> {
    if schema.fields.len() > 6 {
        return None;
    }
    schema
        .fields
        .capacity()
        .checked_mul(size_of::<NativeMetricContract>())?
        .checked_add(schema.version.capacity())
}
fn model(model: &ModelIdentity) -> Option<usize> {
    schema(&model.features)?
        .checked_add(model.version.capacity())?
        .checked_add(model.instrument.capacity())
}
pub(super) fn unavailable(settings: &SharedSettingsSnapshot) -> Option<usize> {
    settings
        .requested_allocation_bytes()?
        .checked_add(size_of::<OpportunitySnapshot>() + 32)
}
pub(super) fn available(source: &AnalysisSnapshot) -> Option<usize> {
    let vector = source.inputs.as_ref()?;
    if vector.values.len() > 6 {
        return None;
    }
    let mut n = vector
        .selection
        .input
        .requested_owned_bytes()?
        .checked_add(
            size_of::<OpportunitySnapshot>()
                + size_of::<AnalysisSnapshot>()
                + size_of::<NativeFeatureVector>()
                + size_of::<SelectedAnalysisFeatures>()
                + 64
                + 32768,
        )?
        .checked_add(
            vector
                .values
                .capacity()
                .checked_mul(size_of::<FeatureScalar>())?,
        )?
        .checked_add(schema(&vector.schema)?)?;
    if let Some(m) = &source.model {
        n = n.checked_add(model(m)?)?;
    }
    // Charge every held slot stamp even if shared with native input; conservative
    // duplication avoids trusting arbitrary public selection.requested_bytes.
    for reading in &vector.selection.metrics {
        if let Some(s) = &reading.source {
            n = n
                .checked_add(size_of::<SourceStamp>() + 16)?
                .checked_add(s.current.route.capacity())?
                .checked_add(s.current.instrument.capacity())?;
        }
    }
    Some(n)
}
