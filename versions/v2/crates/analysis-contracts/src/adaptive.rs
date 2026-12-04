//! Immutable evaluation leases; SHADOW lifecycle is never predictive admission.
use crate::*;
use std::fmt::Debug;
use v2_runtime_core::{BasisPoints, SharedSettingsSnapshot, UnixMicros};
pub const ADAPTIVE_POLICY_VERSION: &str = "adaptive-periodic-ridge-v1";
pub const ADAPTIVE_MAX_ROWS: usize = 4096;
pub const ADAPTIVE_TOTAL_BYTES: usize = 16 * 1024 * 1024;
pub trait PinnedModel: EstimatorPort + Debug {
    fn requested_bytes(&self) -> Option<usize>;
}
#[derive(Clone, Copy, Debug)]
pub struct ShadowEstimate {
    pub terminal: TerminalEstimate,
    pub model_digest: ArtifactDigest,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LearningState {
    Disabled,
    Warming,
    Training,
    Evaluating,
    Retained,
    Promoted,
    Fault,
    Stale,
}
impl LearningState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "DISABLED",
            Self::Warming => "WARMING",
            Self::Training => "TRAINING",
            Self::Evaluating => "EVALUATING",
            Self::Retained => "RETAINED",
            Self::Promoted => "PROMOTED",
            Self::Fault => "FAULT",
            Self::Stale => "STALE",
        }
    }
}
#[derive(Clone, Debug)]
pub struct ModelLifecycle {
    pub settings: SharedSettingsSnapshot,
    pub state: LearningState,
    pub reason: &'static str,
    pub epoch: u64,
    pub active_id: Option<ArtifactDigest>,
    pub candidate_id: Option<ArtifactDigest>,
    pub recorded: usize,
    pub mature: usize,
    pub pending: usize,
    pub excluded: usize,
    pub evicted: usize,
    pub paired: usize,
    pub coalesced: u64,
    pub promotions: u64,
    pub last_training_us: Option<UnixMicros>,
    pub next_due_us: Option<UnixMicros>,
    pub assessed_at_us: UnixMicros,
    pub active_pinball_bps: Option<BasisPoints>,
    pub candidate_pinball_bps: Option<BasisPoints>,
    pub requested_bytes: usize,
}
impl ModelLifecycle {
    pub fn new(settings: SharedSettingsSnapshot, at: UnixMicros) -> Self {
        Self {
            settings,
            state: LearningState::Warming,
            reason: "WAITING_FOR_MATURE_LABELS",
            epoch: 0,
            active_id: None,
            candidate_id: None,
            recorded: 0,
            mature: 0,
            pending: 0,
            excluded: 0,
            evicted: 0,
            paired: 0,
            coalesced: 0,
            promotions: 0,
            last_training_us: None,
            next_due_us: None,
            assessed_at_us: at,
            active_pinball_bps: None,
            candidate_pinball_bps: None,
            requested_bytes: 0,
        }
    }
}
