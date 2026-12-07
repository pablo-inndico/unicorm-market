//! Native publications plus explicit OWNER-supplied lineage. No reduced Settings.
use crate::{
    BookAnalysisSnapshot, FeatureScalar, FeatureSchema, InputReason, NativeMetricContract,
};
use std::sync::Arc;
use v2_runtime_core::{
    ContextSnapshot, DurationMicros, EvidenceSnapshot, PriceQuotePerBase, SharedSettingsSnapshot,
    UnixMicros,
};
/// Each role has a source-local generation/watermark; no global exchange sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputOwner {
    Context,
    ExecutedFlow,
    Liquidity,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceWatermark {
    pub owner: InputOwner,
    pub instrument: String,
    pub route: String,
    pub generation: u64,
    pub sequence: u64,
    pub valid: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceStamp {
    pub current: SourceWatermark,
    pub event_at_us: UnixMicros,
    pub received_at_us: UnixMicros,
    pub calculated_at_us: UnixMicros,
    pub published_at_us: UnixMicros,
    pub publication_revision: u64,
    /// None means retained history has no certified generation scope.
    pub window_generation: Option<u64>,
}
/// Actual represented endpoints, not a TUI depth setting or an infinite book.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookRegion {
    pub bid_levels: usize,
    pub ask_levels: usize,
    pub farthest_bid: PriceQuotePerBase,
    pub farthest_ask: PriceQuotePerBase,
}
#[derive(Clone, Debug)]
pub struct ContextPublication {
    /// Optional v2 owner certificate; absent metadata retains legacy qualification.
    pub sampled: Option<Arc<crate::SampledContextProof>>,
    pub settings: SharedSettingsSnapshot,
    pub snapshot: Arc<ContextSnapshot>,
    pub source: Option<Arc<SourceStamp>>,
    pub region: Option<BookRegion>,
}
#[derive(Clone, Debug)]
pub struct EvidenceLineage {
    pub current: Arc<SourceStamp>,
    pub previous: Option<Arc<SourceStamp>>,
    pub window_us: DurationMicros,
    pub region: Option<BookRegion>,
}
#[derive(Clone, Debug)]
pub struct EvidencePublication {
    pub settings: SharedSettingsSnapshot,
    pub snapshot: Arc<EvidenceSnapshot>,
    pub executed: Option<EvidenceLineage>,
    pub liquidity: Option<EvidenceLineage>,
}
#[derive(Clone, Debug)]
pub struct AnalysisInputView {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub assessed_at_us: UnixMicros,
    pub context: Option<ContextPublication>,
    pub evidence: Option<EvidencePublication>,
    pub book: Option<Arc<BookAnalysisSnapshot>>,
}
/// Available bytes are the OUTER lane's remainder of its existing total8MiB.
#[derive(Clone, Debug)]
pub struct AnalysisReadContext {
    pub settings: SharedSettingsSnapshot,
    pub as_of_us: UnixMicros,
    pub sources: Vec<SourceWatermark>,
    pub available_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeMetricScope {
    pub window_us: DurationMicros,
    pub quality_window_us: DurationMicros,
    pub region: Option<BookRegion>,
    pub previous_sequence: Option<u64>,
    pub temporal_coverage_bps: u64,
    pub sample_coverage_bps: u64,
}
#[derive(Clone, Debug)]
pub struct SelectedNativeMetric {
    pub contract: NativeMetricContract,
    pub value: Option<FeatureScalar>,
    pub reason: InputReason,
    pub source: Option<Arc<SourceStamp>>,
    pub scope: Option<NativeMetricScope>,
}
/// Six independent slots remain visible even if only B1's four qualify.
#[derive(Clone, Debug)]
pub struct SelectedAnalysisFeatures {
    pub input: Arc<AnalysisInputView>,
    pub metrics: [SelectedNativeMetric; 6],
    pub midpoint: Option<PriceQuotePerBase>,
    pub reference_reason: InputReason,
    pub assessed_at_us: UnixMicros,
    pub requested_bytes: usize,
}
#[derive(Clone, Debug)]
pub struct NativeFeatureVector {
    pub selection: Arc<SelectedAnalysisFeatures>,
    pub schema: FeatureSchema,
    pub values: Vec<FeatureScalar>,
    pub as_of_us: UnixMicros,
}

impl NativeFeatureVector {
    /// Reuse the accepted input/result guard before inference, without recomputing metrics.
    pub fn validate_for_model(
        &self,
        model: &crate::ModelIdentity,
        settings: &SharedSettingsSnapshot,
        at: UnixMicros,
    ) -> Result<(), InputReason> {
        super::baseline_result::validate_inputs(self, settings, model, at)
    }
}
