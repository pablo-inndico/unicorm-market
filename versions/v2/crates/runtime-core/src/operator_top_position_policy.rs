//! External operator read models, never internal runtime configuration.
use crate::{DurationMicros, SessionState, UnixMicros};
/// Typed edits of a complete staged candidate; effective only after CLOSED Apply.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopPositionPolicyEdit {
    Toggle,
    CyclePoll,
    CycleMaxAge,
}
/// Runtime-owned configuration state, distinct from live market availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TopPositionRuntimePolicy {
    Unapplied = 0,
    Disabled = 1,
    RequiresApply = 2,
    Current = 3,
}
/// Version1 external read model. Configured modules MUST use the full Settings Arc,
/// never this view. Missing legacy operational timings stay explicitly absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopPositionPolicyView {
    pub schema_version: u16,
    pub assessed_at_us: UnixMicros,
    pub session: SessionState,
    pub runtime_supported: bool,
    pub capture_enabled: bool,
    pub staged_enabled: bool,
    pub staged_poll_us: DurationMicros,
    pub staged_max_age_us: DurationMicros,
    pub applied_schema_version: Option<u32>,
    pub applied_revision: Option<u64>,
    pub applied_fingerprint: Option<u64>,
    pub applied_enabled: Option<bool>,
    pub applied_poll_us: Option<DurationMicros>,
    pub applied_max_age_us: Option<DurationMicros>,
    pub period_us: DurationMicros,
    pub runtime_policy: TopPositionRuntimePolicy,
}
#[cfg(test)]
#[path = "operator_top_position_policy_spec.rs"]
mod spec;
