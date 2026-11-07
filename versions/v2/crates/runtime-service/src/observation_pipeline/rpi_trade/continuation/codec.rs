//! Complete scalar shell payload. Original contributions remain separate frames.
use super::{RpiShellState, validation};
use crate::observation_pipeline::shell_state::{ShellStateError, codec::*};
use v2_market_observation::{FamilyCoverage, MetricSnapshot, PairIdentity, RpiContinuationHeader};
#[path = "legacy.rs"]
mod legacy;

record!(RpiContinuationHeader {
    schema_version: u32, settings_revision: u64, settings_fingerprint: u64, pair: PairIdentity,
    window_us: u64, capacity: usize, retained_samples: usize, total_quantity: f64, rpi_quantity: f64,
    missing_non_rpi: usize, covered_non_rpi: usize, last_sequence: Option<u64>,
    last_receive_time_us: u64, capacity_loss_until_us: u64, overflow_until_us: u64,
    total_words: [u64;34], rpi_words: [u64;34], arithmetic_gaps: usize, arithmetic_invalid: bool,
});
record!(RpiShellState {
    schema_version: u32, settings: v2_runtime_core::SharedSettingsSnapshot,
    domain: Option<RpiContinuationHeader>, latest: Option<[MetricSnapshot;2]>,
    coverage: Option<FamilyCoverage>, generation: u64,
});
fn validate(
    s: &RpiShellState,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    cut: u64,
) -> Result<()> {
    if s.schema_version != 2 {
        return Err(CodecError::Invalid("schema2 RPI shell"));
    }
    validation::state(s, settings, cut)?;
    if let Some(h) = s.domain {
        if h.schema_version != 2 || h.capacity > 262_144 {
            return Err(CodecError::Invalid("schema2 RPI profile"));
        }
        h.validate_for(settings, cut)
            .map_err(ShellStateError::from)?;
    }
    Ok(())
}
impl TryFrom<EncodeRequest<'_, RpiShellState>> for usize {
    type Error = CodecError;
    fn try_from(request: EncodeRequest<'_, RpiShellState>) -> Result<Self> {
        validate(request.state, request.settings, request.cut)?;
        put(request)
    }
}
impl TryFrom<DecodeRequest<'_>> for RpiShellState {
    type Error = CodecError;
    fn try_from(request: DecodeRequest<'_>) -> Result<Self> {
        match decode_versioned(request)? {
            DecodedRpiState::Current(state) => Ok(state),
            DecodedRpiState::Legacy(state) => {
                debug_assert_eq!(state.schema_version, 1);
                Err(CodecError::Invalid(
                    "unsupported legacy RPI arithmetic restoration",
                ))
            }
        }
    }
}

/// Legacy inspection is distinct from a state eligible for current restoration.
// Fixed variants stay below1024 bytes; retain allocation-free state decoding.
#[allow(clippy::large_enum_variant)]
pub(in crate::observation_pipeline) enum DecodedRpiState {
    Legacy(legacy::LegacyRpiShellState),
    Current(RpiShellState),
}
pub(in crate::observation_pipeline) fn decode_versioned(
    request: DecodeRequest<'_>,
) -> Result<DecodedRpiState> {
    let tag = u32::from_le_bytes(
        request
            .bytes
            .get(..4)
            .ok_or(CodecError::Bounds)?
            .try_into()
            .map_err(|_| CodecError::Bounds)?,
    );
    match tag {
        1 => legacy::decode(&request).map(DecodedRpiState::Legacy),
        2 => {
            let state = get(&request)?;
            validate(&state, request.settings, request.cut)?;
            Ok(DecodedRpiState::Current(state))
        }
        _ => Err(CodecError::Invalid("RPI shell version")),
    }
}
#[cfg(test)]
#[path = "exact_codec_spec.rs"]
mod exact_spec;
#[cfg(test)]
#[path = "legacy_spec.rs"]
mod legacy_spec;
#[cfg(test)]
#[path = "codec_spec.rs"]
mod spec;
