use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    CurrentOpenInterestView, OpenInterestObservationSnapshot, OpenInterestPolicy,
    OpenInterestReducer,
};
use crate::ProviderSampleIdentity;

mod quality;
mod validation;

/// In-memory actual reducer state version; this is not a wire-layout version.
pub const OPEN_INTEREST_STATE_SCHEMA_VERSION: u32 = 1;

/// Complete actual reducer state. No I/O handle or reduced Settings authority.
/// Future codecs must preserve float bits, not serialize Rust memory layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenInterestContinuationState {
    pub schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub policy: OpenInterestPolicy,
    pub current: Option<CurrentOpenInterestView>,
    pub selected_mark: Option<(ProviderSampleIdentity, f64)>,
    pub snapshot: OpenInterestObservationSnapshot,
}

/// First rejected structural/causal field, not provider authentication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestStateError {
    pub path: &'static str,
}

impl std::fmt::Display for OpenInterestStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid OI continuation state at {}", self.path)
    }
}
impl std::error::Error for OpenInterestStateError {}

impl OpenInterestContinuationState {
    /// Tests actual initial-state fields, not fence/Settings/storage authority.
    #[must_use]
    pub fn is_genuinely_empty(&self) -> bool {
        self.schema_version == OPEN_INTEREST_STATE_SCHEMA_VERSION
            && self.current.is_none()
            && self.selected_mark.is_none()
            && OpenInterestReducer::new(self.policy)
                .is_ok_and(|empty| empty.snapshot() == self.snapshot)
    }
}

impl OpenInterestReducer {
    /// Exports actual state without refreshing time or recalculating metrics.
    /// The boundary is Unix microseconds, never monotonic queue age or F.
    pub fn export_continuation(
        &self,
        settings: &SharedSettingsSnapshot,
        boundary_admission_us: u64,
    ) -> Result<OpenInterestContinuationState, OpenInterestStateError> {
        let state = OpenInterestContinuationState {
            schema_version: OPEN_INTEREST_STATE_SCHEMA_VERSION,
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            policy: self.policy,
            current: self.current,
            selected_mark: self.mark,
            snapshot: self.snapshot,
        };
        validation::validate(&state, settings, boundary_admission_us)?;
        Ok(state)
    }

    /// Constructs a restored reducer; never mutates the original live owner.
    /// Full Settings input is provenance, not original allocation authentication.
    pub fn restore_continuation(
        state: OpenInterestContinuationState,
        settings: &SharedSettingsSnapshot,
        boundary_admission_us: u64,
    ) -> Result<Self, OpenInterestStateError> {
        validation::validate(&state, settings, boundary_admission_us)?;
        Ok(Self {
            policy: state.policy,
            current: state.current,
            mark: state.selected_mark,
            snapshot: state.snapshot,
        })
    }
}

#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
