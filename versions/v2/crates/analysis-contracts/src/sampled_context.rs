//! Owner-issued sampled-price support, distinct from raw-event continuity.
use crate::InputReason;
use std::sync::Arc;
use v2_runtime_core::{ContextFeatures, ContextSnapshot, SharedSettingsSnapshot};
pub const SAMPLED_CONTEXT_ROUTE_V2: &str = "canonical-context-sampled-v2";
#[derive(Clone, Debug, Default)]
pub struct SampledWindowProof {
    pub window_us: u64,
    pub first_index: Option<u64>,
    pub last_index: Option<u64>,
    pub observations: u64,
    pub predecessor_index: Option<u64>,
    pub predecessor_known: bool,
    pub contributions_observed: bool,
}
impl SampledWindowProof {
    /// Validate retained contributions and the predecessor of the oldest return.
    pub fn validate(
        &self,
        f: &ContextFeatures,
        cadence: u64,
        last: u64,
    ) -> Result<(), InputReason> {
        if !self.predecessor_known || !self.contributions_observed {
            return Err(InputReason::MissingProvenance);
        }
        let first = self.first_index.ok_or(InputReason::MissingProvenance)?;
        if self.window_us != f.window_us
            || self.last_index != Some(last)
            || self.observations != f.observations
            || first > last
            || self.predecessor_index.is_some_and(|p| p >= first)
            || last
                .checked_sub(first)
                .and_then(|span| span.checked_mul(cadence))
                != Some(f.covered_duration_us)
            || last.checked_sub(first).and_then(|span| span.checked_add(1))
                != Some(f.expected_samples)
            || f.expected_samples.checked_sub(f.observations) != Some(f.missing_samples)
        {
            return Err(InputReason::WrongScope);
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct SampledContextProof {
    pub settings: SharedSettingsSnapshot,
    pub context: Arc<ContextSnapshot>,
    pub series_epoch: u64,
    pub fast: SampledWindowProof,
    pub slow: SampledWindowProof,
    pub raw_transitions: u64,
    pub raw_gaps: u64,
    pub unknown_transitions: u64,
    pub missing_publications: u64,
}
impl SampledContextProof {
    /// Pointer identity binds complete Settings and the exact native calculation.
    pub fn validate_identity(
        &self,
        s: &SharedSettingsSnapshot,
        c: &Arc<ContextSnapshot>,
        epoch: u64,
    ) -> Result<(), InputReason> {
        if !Arc::ptr_eq(&self.settings, s) {
            return Err(InputReason::ForeignSettings);
        }
        if !Arc::ptr_eq(&self.context, c) {
            return Err(InputReason::MissingProvenance);
        }
        if epoch == 0 || epoch != self.series_epoch {
            return Err(InputReason::GenerationChanged);
        }
        Ok(())
    }
}
