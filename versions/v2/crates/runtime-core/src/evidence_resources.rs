//! Immutable engineering allocation limits, independent of quantitative formulas.
use crate::EvidenceReplayPolicy;
/// Closed versions keep replay semantics explicit. No arbitrary unbounded capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum EvidenceResourcePolicy {
    #[default]
    LegacyV1,
    /// Fixed before outcomes from the measured busy BTCUSDT120s demand.
    ActiveWindowV1,
}
impl EvidenceResourcePolicy {
    pub const fn executed_flow_capacity(self) -> usize {
        match self {
            Self::LegacyV1 => 4096,
            Self::ActiveWindowV1 => 131072,
        }
    }
    pub const fn version(self) -> &'static str {
        match self {
            Self::LegacyV1 => "evidence-resources-legacy-v1",
            Self::ActiveWindowV1 => "evidence-resources-active-window-v1",
        }
    }
}
/// Additive replay boundary. Legacy dataset codecs carry only LegacyV1 policy;
/// callers using larger resources must retain this complete envelope separately.
#[derive(Clone, Debug)]
pub struct EvidenceReplayEnvelope {
    pub calculation: EvidenceReplayPolicy,
    pub resources: EvidenceResourcePolicy,
}
