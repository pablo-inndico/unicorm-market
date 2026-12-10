//! Shared read-only input for future Economics/Risk, never execution authority.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
pub const ANALYSIS_HANDOFF_SCHEMA_VERSION: u16 = 1;
pub const ANALYSIS_HANDOFF_POLICY_VERSION: &str = "analysis-economics-risk-v1";
#[derive(Clone, Debug)]
pub struct AnalysisHandoffRequest {
    pub schema_version: u16,
    pub source: Arc<AnalysisComposition>,
    pub payoff: Arc<PayoffAuthoritySnapshot>,
}
/// Analysis cannot express an entry permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandoffEntryAuthority {
    NotGranted,
}
/// Requirement on a future independent owner, not a performed Risk assessment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandoffRiskAuthority {
    RequiresIndependentAssessment,
}
/// Negative-only classification supplied by future Economics; no calculation here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetEconomicsLimitation {
    Unavailable,
    Insufficient,
}
/// Downstream compatibility constraint, NOT a final Decision or order command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NonEntryRequirement {
    WatchOrNoTrade,
    NoTrade,
}
/// Direction, confidence and terminal quantiles cannot override these constraints.
pub const fn non_entry_requirement(limitation: NetEconomicsLimitation) -> NonEntryRequirement {
    match limitation {
        NetEconomicsLimitation::Unavailable => NonEntryRequirement::WatchOrNoTrade,
        NetEconomicsLimitation::Insufficient => NonEntryRequirement::NoTrade,
    }
}
/// One immutable object may be shared by both future consumers. They must validate
/// against actual current owners/original request before current reuse.
/// Send+Sync is thread safety, not a guarantee about arbitrary implementations.
/// Implementations must use borrowed getters and bounded pure validation only.
pub trait AnalysisHandoffPort: Send + Sync {
    fn request(&self) -> &Arc<AnalysisHandoffRequest>;
    fn assessed_at_us(&self) -> UnixMicros;
    fn expires_at_us(&self) -> Option<UnixMicros>;
    fn requested_bytes(&self) -> usize;
    fn validate(
        &self,
        original: &Arc<AnalysisHandoffRequest>,
        model: Option<&ModelManifest>,
        vector: Option<&Arc<NativeFeatureVector>>,
        context: &AnalysisReadContext,
    ) -> Result<(), InputReason>;
    fn source(&self) -> &Arc<AnalysisComposition> {
        &self.request().source
    }
    fn payoff(&self) -> &Arc<PayoffAuthoritySnapshot> {
        &self.request().payoff
    }
    fn settings(&self) -> &SharedSettingsSnapshot {
        &self.request().source.settings
    }
    fn schema_version(&self) -> u16 {
        self.request().schema_version
    }
    fn policy_version(&self) -> &'static str {
        ANALYSIS_HANDOFF_POLICY_VERSION
    }
    fn entry_authority(&self) -> HandoffEntryAuthority {
        HandoffEntryAuthority::NotGranted
    }
    fn risk_authority(&self) -> HandoffRiskAuthority {
        HandoffRiskAuthority::RequiresIndependentAssessment
    }
}
