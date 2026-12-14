//! Deterministic explanation metadata; no score, probability or action authority.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
mod codes;
pub use codes::{explanation_reason, explanation_relation};
pub const EXPLANATION_SCHEMA_VERSION: u16 = 1;
pub const EXPLANATION_SCRATCH_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExplanationRow {
    pub metric: BaselineMetric,
    pub relation: ThesisRelation,
    pub reason: InputReason,
    pub code: &'static str,
    pub text: &'static str,
    /// Membership only, NOT causal attribution or a directional contribution.
    pub model_input: bool,
}

/// Validate with the original input and current context before publication/reuse.
/// Display projections are external DTOs, never replacement analytical inputs.
#[derive(Clone, Debug)]
pub struct ExplanationSnapshot {
    pub schema_version: u16,
    pub settings: SharedSettingsSnapshot,
    pub input: Arc<AnalysisInputView>,
    pub thesis: Option<Arc<DescriptiveThesis>>,
    pub opportunity: Option<Arc<OpportunitySnapshot>>,
    pub thesis_state: AnalysisState,
    pub thesis_reason: InputReason,
    pub opportunity_state: AnalysisState,
    pub opportunity_reason: InputReason,
    pub agreement: Option<ThesisAgreement>,
    pub thesis_code: &'static str,
    pub thesis_text: &'static str,
    pub opportunity_code: &'static str,
    pub opportunity_text: &'static str,
    /// Display priority: opportunity failure, then thesis failure. Not a score.
    pub dominant_reason: InputReason,
    pub rows: [ExplanationRow; 6],
    pub assessed_at_us: UnixMicros,
    pub expires_at_us: Option<UnixMicros>,
    pub requested_bytes: usize,
}
impl ExplanationSnapshot {
    /// Exact consumed reading; absent sections have no made-up reading/reference.
    pub fn reading(&self, metric: BaselineMetric) -> Option<&SelectedNativeMetric> {
        if let Some(t) = &self.thesis {
            return Some(&t.selection.metrics[metric as usize]);
        }
        if self.rows[metric as usize].model_input {
            return self
                .opportunity
                .as_ref()?
                .analysis()?
                .inputs
                .as_ref()
                .map(|v| &v.selection.metrics[metric as usize]);
        }
        None
    }
    pub fn model(&self) -> Option<&ModelIdentity> {
        self.opportunity.as_ref()?.analysis()?.model.as_ref()
    }
}
