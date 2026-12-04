//! External display DTO/codec only; never reconstructs Settings or domain authority.
use crate::*;
use serde::{Deserialize, Serialize};
use v2_runtime_core::MeasurementUnit;
pub const EXPLANATION_WIRE_MAX_BYTES: usize = 32768;
mod codec;
mod coherence;
mod projection;
pub use codec::{decode_explanation, encode_explanation};
pub use projection::project_explanation;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplanationSourceView {
    pub owner: String,
    pub instrument: String,
    pub route: String,
    pub generation: u64,
    pub sequence: u64,
    pub publication_revision: u64,
    pub event_at_us: u64,
    pub received_at_us: u64,
    pub calculated_at_us: u64,
    pub published_at_us: u64,
    pub window_generation: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplanationScopeView {
    pub window_us: u64,
    pub quality_window_us: u64,
    pub previous_sequence: Option<u64>,
    pub temporal_coverage_bps: u64,
    pub sample_coverage_bps: u64,
    pub bid_levels: Option<usize>,
    pub ask_levels: Option<usize>,
    pub farthest_bid_bits: Option<u64>,
    pub farthest_ask_bits: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplanationRowView {
    pub metric: usize,
    pub namespace: String,
    pub definition_version: String,
    #[serde(with = "codec::unit")]
    pub unit: MeasurementUnit,
    pub relation: String,
    pub reason: String,
    pub code: String,
    pub text: String,
    pub model_input: bool,
    /// Lossless external float representation; decoded at this boundary, no unit conversion.
    pub value_bits: Option<u64>,
    pub source: Option<ExplanationSourceView>,
    pub scope: Option<ExplanationScopeView>,
}
impl ExplanationRowView {
    pub fn value(&self) -> Option<f64> {
        self.value_bits.map(f64::from_bits)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplanationModelView {
    pub kind: String,
    pub version: String,
    pub feature_version: String,
    pub instrument: String,
    pub venue: String,
    pub market_type: String,
    pub horizon_us: u64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplanationView {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub pair: String,
    pub horizon_us: u64,
    pub input_assessed_at_us: u64,
    pub assessed_at_us: u64,
    pub expires_at_us: Option<u64>,
    pub thesis_state: String,
    pub thesis_reason: String,
    pub thesis_code: String,
    pub thesis_text: String,
    pub agreement: Option<String>,
    pub opportunity_state: String,
    pub opportunity_reason: String,
    pub opportunity_code: String,
    pub opportunity_text: String,
    pub dominant_reason: String,
    pub model: Option<ExplanationModelView>,
    /// Unchanged center, q10, q50, q90 IEEE bits; not profit/hit probabilities.
    pub terminal_return_bits: Option<[u64; 4]>,
    pub origin_at_us: Option<u64>,
    pub outcome_at_us: Option<u64>,
    pub opportunity_expires_at_us: Option<u64>,
    pub rows: [ExplanationRowView; 6],
}

/// Validate a display section directly when embedded in the existing envelope.
/// Does not serialize, reconstruct domain references or grant analytical authority.
pub fn validate_explanation_view(view: &ExplanationView) -> Result<(), InputReason> {
    codec::validate(view)
}
