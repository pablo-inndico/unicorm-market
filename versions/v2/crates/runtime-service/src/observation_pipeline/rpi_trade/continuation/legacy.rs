//! Validated V1 content for read-only inspection; never a current runtime state.
use super::*;
use v2_runtime_core::{BaseQuantity, DurationMicros, SharedSettingsSnapshot, UnixMicros};
#[path = "legacy/validation.rs"]
mod validation;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct LegacyRpiHeader {
    pub schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub pair: PairIdentity,
    pub window_us: DurationMicros,
    pub capacity: usize,
    pub retained_samples: usize,
    pub total_quantity: BaseQuantity,
    pub rpi_quantity: BaseQuantity,
    pub missing_non_rpi: usize,
    pub covered_non_rpi: usize,
    pub last_sequence: Option<u64>,
    pub last_receive_time_us: UnixMicros,
    pub capacity_loss_until_us: UnixMicros,
    pub overflow_until_us: UnixMicros,
}
impl LegacyRpiHeader {
    pub const SCHEMA_VERSION: u32 = 1;
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct LegacyRpiShellState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub domain: Option<LegacyRpiHeader>,
    pub latest: Option<[MetricSnapshot; 2]>,
    pub coverage: Option<FamilyCoverage>,
    pub generation: u64,
}
impl LegacyRpiShellState {
    pub const SCHEMA_VERSION: u32 = 1;
}

record!(LegacyRpiHeader {
    schema_version: u32, settings_revision: u64, settings_fingerprint: u64, pair: PairIdentity,
    window_us: u64, capacity: usize, retained_samples: usize, total_quantity: f64, rpi_quantity: f64,
    missing_non_rpi: usize, covered_non_rpi: usize, last_sequence: Option<u64>,
    last_receive_time_us: u64, capacity_loss_until_us: u64, overflow_until_us: u64,
});
record!(LegacyRpiShellState {
    schema_version: u32, settings: SharedSettingsSnapshot,
    domain: Option<LegacyRpiHeader>, latest: Option<[MetricSnapshot; 2]>,
    coverage: Option<FamilyCoverage>, generation: u64,
});

/// Preserves the original rules and bits; supplies no V2 accumulator or authority.
pub(super) fn decode(request: &DecodeRequest<'_>) -> Result<LegacyRpiShellState> {
    let state: LegacyRpiShellState = get(request)?;
    validation::state(&state, request.settings, request.cut)?;
    if let Some(header) = state.domain {
        if header.schema_version != 1 || header.capacity > 262_144 {
            return Err(CodecError::Invalid("schema1 RPI profile"));
        }
        validation::header(&header, request.settings, request.cut)
            .map_err(ShellStateError::from)?;
    }
    Ok(state)
}
