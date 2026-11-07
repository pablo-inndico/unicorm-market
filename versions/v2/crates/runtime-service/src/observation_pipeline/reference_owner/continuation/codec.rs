//! Complete domain and independent cache, validated without refreshing time.
use super::{ReferenceShellState, validation};
use crate::observation_pipeline::shell_state::{ShellStateError, codec::*};
use v2_market_observation::{
    ReferenceContinuationState, ReferenceObservationReducer, ReferenceObservationSnapshot,
};

record!(ReferenceShellState {
    schema_version: u32, settings: v2_runtime_core::SharedSettingsSnapshot,
    domain: ReferenceContinuationState, stale_after_us: u64, max_cross_source_skew_us: u64,
    next_admission_ordinal: u64, latest: Option<ReferenceObservationSnapshot>,
});
fn validate(
    s: &ReferenceShellState,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    cut: u64,
) -> Result<()> {
    if s.schema_version != 1
        || s.domain.schema_version != 1
        || s.latest.is_some_and(|v| v.schema_version != 1)
    {
        return Err(CodecError::Invalid("schema1 Reference"));
    }
    validation::state(s, settings, cut)?;
    let _checked = ReferenceObservationReducer::restore_continuation(s.domain, settings, cut)
        .map_err(ShellStateError::from)?;
    Ok(())
}
impl TryFrom<EncodeRequest<'_, ReferenceShellState>> for usize {
    type Error = CodecError;
    fn try_from(request: EncodeRequest<'_, ReferenceShellState>) -> Result<Self> {
        validate(request.state, request.settings, request.cut)?;
        put(request)
    }
}
impl TryFrom<DecodeRequest<'_>> for ReferenceShellState {
    type Error = CodecError;
    fn try_from(request: DecodeRequest<'_>) -> Result<Self> {
        let state = get(&request)?;
        validate(&state, request.settings, request.cut)?;
        Ok(state)
    }
}
#[cfg(test)]
#[path = "codec_spec.rs"]
mod spec;
