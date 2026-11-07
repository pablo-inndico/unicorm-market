//! Full raw admission/telemetry state, not a presentation overlay.
use super::{FamilyContinuationState, FamilyRow};
use crate::observation_pipeline::shell_state::codec::*;
use v2_market_observation::{
    FamilyCoverage, FamilyRuntimeTelemetry, LimitationCode, ObservationAvailability,
    ObservationFamily, SourceIdentity,
};

record!(FamilyRow {
    family: ObservationFamily, last_source: Option<SourceIdentity>, coverage: Option<FamilyCoverage>,
    generation: u64, last_sequence: u64, observed: u64, lost: u64, last_receive_time_us: u64,
    availability: ObservationAvailability, limitations_len: usize,
    limitations: [Option<LimitationCode>;64], telemetry: FamilyRuntimeTelemetry,
});
record!(FamilyContinuationState {
    schema_version: u32,
    settings: v2_runtime_core::SharedSettingsSnapshot,
    rows: [FamilyRow; 12],
});
impl TryFrom<EncodeRequest<'_, FamilyContinuationState>> for usize {
    type Error = CodecError;
    fn try_from(request: EncodeRequest<'_, FamilyContinuationState>) -> Result<Self> {
        if request.state.schema_version != 1 {
            return Err(CodecError::Invalid("schema1 family"));
        }
        request.state.validate(request.settings, request.cut)?;
        put(request)
    }
}
impl TryFrom<DecodeRequest<'_>> for FamilyContinuationState {
    type Error = CodecError;
    fn try_from(request: DecodeRequest<'_>) -> Result<Self> {
        let state: Self = get(&request)?;
        if state.schema_version != 1 {
            return Err(CodecError::Invalid("schema1 family"));
        }
        state.validate(request.settings, request.cut)?;
        Ok(state)
    }
}
#[cfg(test)]
#[path = "codec_spec.rs"]
mod spec;
