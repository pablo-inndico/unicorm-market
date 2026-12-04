//! Optional external projection only. Internal consumers keep the complete Settings Arc.
use crate::{ADAPTIVE_MAX_ROWS, ADAPTIVE_TOTAL_BYTES, ModelLifecycle};
use serde::{Deserialize, Serialize};
use v2_runtime_core::{AdaptiveModelPolicy, BasisPoints, SharedSettingsSnapshot};
mod edit;
pub use edit::{AdaptiveEdit, decode_analysis_edit, encode_adaptive_edit};
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PolicyView {
    pub enabled: bool,
    pub update_interval_us: u64,
    pub retention_us: u64,
    pub minimum_pairs: usize,
}
impl From<AdaptiveModelPolicy> for PolicyView {
    fn from(p: AdaptiveModelPolicy) -> Self {
        Self {
            enabled: p.enabled,
            update_interval_us: p.update_interval_us,
            retention_us: p.retention_us,
            minimum_pairs: p.minimum_pairs,
        }
    }
}
impl PolicyView {
    fn valid(self) -> bool {
        AdaptiveModelPolicy {
            enabled: self.enabled,
            update_interval_us: self.update_interval_us,
            retention_us: self.retention_us,
            minimum_pairs: self.minimum_pairs,
        }
        .valid()
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LifecycleView {
    pub state: String,
    pub reason: String,
    pub epoch: u64,
    pub active_id: Option<String>,
    pub candidate_id: Option<String>,
    pub recorded: usize,
    pub mature: usize,
    pub pending: usize,
    pub excluded: usize,
    pub evicted: usize,
    pub paired: usize,
    pub coalesced: u64,
    pub promotions: u64,
    pub last_training_us: Option<u64>,
    pub next_due_us: Option<u64>,
    pub assessed_at_us: u64,
    pub active_pinball_bps: Option<BasisPoints>,
    pub candidate_pinball_bps: Option<BasisPoints>,
    pub requested_bytes: usize,
}
impl From<&ModelLifecycle> for LifecycleView {
    fn from(v: &ModelLifecycle) -> Self {
        Self {
            state: v.state.as_str().into(),
            reason: v.reason.into(),
            epoch: v.epoch,
            active_id: v.active_id.map(|x| x.hex()),
            candidate_id: v.candidate_id.map(|x| x.hex()),
            recorded: v.recorded,
            mature: v.mature,
            pending: v.pending,
            excluded: v.excluded,
            evicted: v.evicted,
            paired: v.paired,
            coalesced: v.coalesced,
            promotions: v.promotions,
            last_training_us: v.last_training_us,
            next_due_us: v.next_due_us,
            assessed_at_us: v.assessed_at_us,
            active_pinball_bps: v.active_pinball_bps,
            candidate_pinball_bps: v.candidate_pinball_bps,
            requested_bytes: v.requested_bytes,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdaptiveView {
    pub schema_version: u16,
    pub source_revision: Option<u64>,
    pub source_fingerprint: Option<u64>,
    pub session_open: bool,
    pub staged: PolicyView,
    pub applied: Option<PolicyView>,
    pub lifecycle: Option<LifecycleView>,
}
impl AdaptiveView {
    pub fn new(
        settings: Option<&SharedSettingsSnapshot>,
        staged: AdaptiveModelPolicy,
        session_open: bool,
    ) -> Self {
        Self {
            schema_version: 1,
            source_revision: settings.map(|s| s.revision()),
            source_fingerprint: settings.map(|s| s.fingerprint()),
            session_open,
            staged: staged.into(),
            applied: settings.map(|s| s.candidate().adaptive_model.into()),
            lifecycle: None,
        }
    }
    pub(crate) fn validate(&self, e: &crate::analysis_channel::AnalysisEnvelope) -> bool {
        self.schema_version == 1
            && self.source_revision == e.settings_revision
            && self.source_fingerprint == e.settings_fingerprint
            && self.staged.valid()
            && self.applied.is_none_or(PolicyView::valid)
            && self.lifecycle.as_ref().is_none_or(|v| {
                [
                    "DISABLED",
                    "WARMING",
                    "TRAINING",
                    "EVALUATING",
                    "RETAINED",
                    "PROMOTED",
                    "FAULT",
                    "STALE",
                ]
                .contains(&v.state.as_str())
                    && !v.reason.is_empty()
                    && v.reason.len() <= 96
                    && !v.reason.chars().any(char::is_control)
                    && v.recorded <= ADAPTIVE_MAX_ROWS
                    && v.mature
                        .checked_add(v.pending)
                        .and_then(|n| n.checked_add(v.excluded))
                        == Some(v.recorded)
                    && v.paired <= ADAPTIVE_MAX_ROWS
                    && v.requested_bytes <= ADAPTIVE_TOTAL_BYTES
                    && v.assessed_at_us <= e.assessed_at_us
                    && v.last_training_us.is_none_or(|at| at <= v.assessed_at_us)
                    && [&v.active_id, &v.candidate_id]
                        .into_iter()
                        .flatten()
                        .all(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                    && [v.active_pinball_bps, v.candidate_pinball_bps]
                        .into_iter()
                        .flatten()
                        .all(|x| x.is_finite() && x >= 0.)
            })
    }
}
