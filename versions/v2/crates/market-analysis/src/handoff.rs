//! Checked immutable delivery. No Economics/Risk engine, ports, waits or orders.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::UnixMicros;
mod validation;
/// Private fields prevent bypassing the production preparation path.
#[derive(Clone, Debug)]
pub struct AnalysisHandoffSnapshot {
    request: Arc<AnalysisHandoffRequest>,
    assessed_at_us: UnixMicros,
    expires_at_us: Option<UnixMicros>,
    requested_bytes: usize,
}
pub fn prepare_analysis_handoff(
    request: Arc<AnalysisHandoffRequest>,
    model: Option<&ModelManifest>,
    vector: Option<&Arc<NativeFeatureVector>>,
    context: &AnalysisReadContext,
) -> Result<Arc<AnalysisHandoffSnapshot>, InputReason> {
    let (expires_at_us, requested_bytes) = validation::check(&request, model, vector, context)?;
    Ok(Arc::new(AnalysisHandoffSnapshot {
        request,
        assessed_at_us: context.as_of_us,
        expires_at_us,
        requested_bytes,
    }))
}
impl AnalysisHandoffPort for AnalysisHandoffSnapshot {
    fn request(&self) -> &Arc<AnalysisHandoffRequest> {
        &self.request
    }
    fn assessed_at_us(&self) -> UnixMicros {
        self.assessed_at_us
    }
    fn expires_at_us(&self) -> Option<UnixMicros> {
        self.expires_at_us
    }
    fn requested_bytes(&self) -> usize {
        self.requested_bytes
    }
    fn validate(
        &self,
        original: &Arc<AnalysisHandoffRequest>,
        model: Option<&ModelManifest>,
        vector: Option<&Arc<NativeFeatureVector>>,
        c: &AnalysisReadContext,
    ) -> Result<(), InputReason> {
        if !Arc::ptr_eq(original, &self.request) {
            return Err(InputReason::MissingProvenance);
        }
        if !Arc::ptr_eq(&self.request.source.settings, &c.settings) {
            return Err(InputReason::ForeignSettings);
        }
        if c.as_of_us < self.assessed_at_us {
            return Err(InputReason::FutureInput);
        }
        if self.requested_bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
            return Err(InputReason::Capacity);
        }
        let (expiry, bytes) = validation::check(&self.request, model, vector, c)?;
        if expiry != self.expires_at_us || bytes != self.requested_bytes {
            return Err(InputReason::WrongDefinition);
        }
        Ok(())
    }
}
