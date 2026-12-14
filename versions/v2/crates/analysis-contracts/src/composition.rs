//! One internally shared descriptive result; predictive activation remains gated.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
#[derive(Clone, Debug)]
pub struct AnalysisComposition {
    pub settings: SharedSettingsSnapshot,
    pub input: Arc<AnalysisInputView>,
    pub thesis: Arc<DescriptiveThesis>,
    pub opportunity: Arc<OpportunitySnapshot>,
    pub explanation: Arc<ExplanationSnapshot>,
    pub assessed_at_us: UnixMicros,
    pub requested_bytes: usize,
    /// Exact immutable model consumed by this evaluation, not the newest model.
    pub model: Option<Arc<dyn PinnedModel>>,
}
