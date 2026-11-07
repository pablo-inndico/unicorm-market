//! Raw owner admission state only. Callers must not pass publication's overlaid copy.
use crate::observation_pipeline::shell_state::{ShellStateError, ensure, scope};
use v2_market_observation::{
    FamilyCoverage, FamilyRuntimeTelemetry, FamilySnapshot, LimitationCode,
    ObservationAvailability, ObservationFamily, SourceIdentity,
};
use v2_runtime_core::SharedSettingsSnapshot;
const LIMITS: usize = 64;
pub(in crate::observation_pipeline) mod codec;

/// Every raw field, preserving ordered limitations and all telemetry without normalization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct FamilyRow {
    pub family: ObservationFamily,
    pub last_source: Option<SourceIdentity>,
    pub coverage: Option<FamilyCoverage>,
    pub generation: u64,
    pub last_sequence: u64,
    pub observed: u64,
    pub lost: u64,
    pub last_receive_time_us: u64,
    pub availability: ObservationAvailability,
    pub limitations_len: usize,
    pub limitations: [Option<LimitationCode>; LIMITS],
    pub telemetry: FamilyRuntimeTelemetry,
}
impl From<&FamilySnapshot> for FamilyRow {
    fn from(v: &FamilySnapshot) -> Self {
        let mut limitations = [None; LIMITS];
        for (slot, code) in limitations.iter_mut().zip(v.limitations.iter()) {
            *slot = Some(*code);
        }
        Self {
            family: v.family,
            last_source: v.last_source,
            coverage: v.coverage,
            generation: v.generation,
            last_sequence: v.last_sequence,
            observed: v.observed,
            lost: v.lost,
            last_receive_time_us: v.last_receive_time_us,
            availability: v.availability,
            limitations_len: v.limitations.len(),
            limitations,
            telemetry: v.telemetry,
        }
    }
}
impl From<FamilyRow> for FamilySnapshot {
    fn from(v: FamilyRow) -> Self {
        Self {
            family: v.family,
            last_source: v.last_source,
            coverage: v.coverage,
            generation: v.generation,
            last_sequence: v.last_sequence,
            observed: v.observed,
            lost: v.lost,
            last_receive_time_us: v.last_receive_time_us,
            availability: v.availability,
            limitations: v.limitations.into_iter().flatten().collect(),
            telemetry: v.telemetry,
        }
    }
}

/// Fixed canonical family order plus the complete immutable Settings handle.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct FamilyContinuationState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub rows: [FamilyRow; ObservationFamily::ALL.len()],
}
impl FamilyContinuationState {
    pub const SCHEMA_VERSION: u32 = 1;
    fn validate(&self, settings: &SharedSettingsSnapshot, cut: u64) -> Result<(), ShellStateError> {
        ensure(
            self.schema_version == Self::SCHEMA_VERSION,
            "families.schema",
        )?;
        scope(&self.settings, settings)?;
        for (row, expected) in self.rows.iter().zip(ObservationFamily::ALL) {
            ensure(
                row.family == expected && row.last_receive_time_us <= cut,
                "families.order_time",
            )?;
            if let Some(source) = row.last_source {
                ensure(
                    source.pair.as_str() == settings.pair().as_str()
                        && source.settings_revision == settings.revision()
                        && source.settings_fingerprint == settings.fingerprint()
                        && source.source_generation <= row.generation,
                    "families.source",
                )?;
            }
            if let Some(coverage) = row.coverage {
                ensure(
                    coverage.complete_samples <= coverage.retained_samples,
                    "families.coverage",
                )?;
                if row.family == ObservationFamily::ExecutedTrade {
                    ensure(
                        settings
                            .candidate()
                            .observation_policy
                            .high_rate_queue_capacity
                            .checked_mul(32)
                            .is_some_and(|cap| coverage.retained_samples <= cap),
                        "families.coverage_capacity",
                    )?;
                }
            }
            ensure(row.limitations_len <= LIMITS, "families.limitations.count")?;
            for (i, code) in row.limitations.iter().enumerate() {
                ensure(
                    code.is_some() == (i < row.limitations_len),
                    "families.limitations.layout",
                )?;
                if let Some(code) = code {
                    ensure(
                        !row.limitations[..i].contains(&Some(*code)),
                        "families.limitations.duplicate",
                    )?;
                }
            }
        }
        Ok(())
    }
}
impl TryFrom<(&[FamilySnapshot], &SharedSettingsSnapshot, u64)> for FamilyContinuationState {
    type Error = ShellStateError;
    /// Capture actual owner rows, never a status publication overlay. No history auth is implied.
    fn try_from(
        (families, settings, cut): (&[FamilySnapshot], &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        ensure(
            families.len() == ObservationFamily::ALL.len(),
            "families.count",
        )?;
        ensure(
            families.iter().all(|v| v.limitations.len() <= LIMITS),
            "families.limitations.count",
        )?;
        let state = Self {
            schema_version: Self::SCHEMA_VERSION,
            settings: settings.clone(),
            rows: std::array::from_fn(|i| FamilyRow::from(&families[i])),
        };
        state.validate(settings, cut)?;
        Ok(state)
    }
}

/// Local typed request allows a standard fallible conversion into the existing Vec.
pub(in crate::observation_pipeline) struct FamilyRestoreRequest<'a> {
    pub state: FamilyContinuationState,
    pub settings: &'a SharedSettingsSnapshot,
    pub cut: u64,
}
impl TryFrom<FamilyRestoreRequest<'_>> for Vec<FamilySnapshot> {
    type Error = ShellStateError;
    /// Validate ALL fixed rows before allocating/restoring any destination family.
    fn try_from(request: FamilyRestoreRequest<'_>) -> Result<Self, Self::Error> {
        request.state.validate(request.settings, request.cut)?;
        Ok(request.state.rows.into_iter().map(Into::into).collect())
    }
}
#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
