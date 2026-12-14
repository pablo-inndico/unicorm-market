//! External operator DTOs ONLY: never internal Settings or analytical inputs.
use serde::{Deserialize, Serialize};
use v2_runtime_core::{
    BasisPoints, DurationMicros, PriceQuotePerBase, QuoteAmount, Ratio, UnixMicros,
};
mod codec;
mod policy;
pub(crate) use codec::valid;
pub use codec::{decode_book_edit, decode_book_view, encode_book_edit, encode_book_view};
pub use policy::{BookEdit, BookPolicyWire};
pub const BOOK_WIRE_MAX_BYTES: usize = 65536;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookMetrics {
    pub samples: usize,
    pub current_us: Option<DurationMicros>,
    pub p50_us: Option<DurationMicros>,
    pub p95_us: Option<DurationMicros>,
    pub p99_us: Option<DurationMicros>,
    pub max_us: Option<DurationMicros>,
    pub readiness: String,
    pub replacements: u64,
    pub publication_skips: u64,
    pub deadline_misses: u64,
    pub owned_bytes: usize,
}
impl Default for BookMetrics {
    fn default() -> Self {
        Self {
            samples: 0,
            current_us: None,
            p50_us: None,
            p95_us: None,
            p99_us: None,
            max_us: None,
            readiness: "NO_SAMPLES".into(),
            replacements: 0,
            publication_skips: 0,
            deadline_misses: 0,
            owned_bytes: 0,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookBandRow {
    pub lower_bps: BasisPoints,
    pub upper_bps: BasisPoints,
    pub bid_quote: Option<QuoteAmount>,
    pub ask_quote: Option<QuoteAmount>,
    pub bid_cumulative_quote: Option<QuoteAmount>,
    pub ask_cumulative_quote: Option<QuoteAmount>,
    pub imbalance: Option<Ratio>,
    pub bid_top_price: Option<PriceQuotePerBase>,
    pub ask_top_price: Option<PriceQuotePerBase>,
    pub bid_top_share: Option<Ratio>,
    pub ask_top_share: Option<Ratio>,
    pub bid_gap_bps: Option<BasisPoints>,
    pub ask_gap_bps: Option<BasisPoints>,
    pub bid_recovery: Option<Ratio>,
    pub ask_recovery: Option<Ratio>,
    pub bid_addition_quote: Option<QuoteAmount>,
    pub ask_addition_quote: Option<QuoteAmount>,
    pub bid_reduction_quote: Option<QuoteAmount>,
    pub ask_reduction_quote: Option<QuoteAmount>,
    pub bid_recovery_state: String,
    pub ask_recovery_state: String,
    pub bid_structure_reason: String,
    pub ask_structure_reason: String,
    pub bid_reason: String,
    pub ask_reason: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookAnchorRow {
    pub side: String,
    pub price: PriceQuotePerBase,
    pub occupancy: Option<Ratio>,
    pub coverage_bps: u16,
    pub run_us: DurationMicros,
    pub ready: bool,
    pub reason: String,
}
/// Snapshot-only external projection. All calculations are supplied by runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookView {
    pub schema_version: u16,
    pub status: String,
    pub reason: String,
    pub session_open: bool,
    pub runtime_supported: bool,
    pub staged: BookPolicyWire,
    pub applied: Option<BookPolicyWire>,
    pub applied_revision: Option<u64>,
    pub applied_fingerprint: Option<u64>,
    pub pair: String,
    pub route: String,
    pub source_generation: u64,
    pub sequence: u64,
    pub assessed_at_us: UnixMicros,
    pub age_us: Option<DurationMicros>,
    pub provenance: Option<BookProvenance>,
    pub metrics: BookMetrics,
    pub bands: Vec<BookBandRow>,
    pub anchors: Vec<BookAnchorRow>,
}
impl BookView {
    pub fn empty(status: &str, reason: &str) -> Self {
        Self {
            schema_version: 1,
            status: status.into(),
            reason: reason.into(),
            session_open: false,
            runtime_supported: true,
            staged: BookPolicyWire::default(),
            applied: None,
            applied_revision: None,
            applied_fingerprint: None,
            pair: String::new(),
            route: String::new(),
            source_generation: 0,
            sequence: 0,
            assessed_at_us: 0,
            age_us: None,
            provenance: None,
            metrics: BookMetrics::default(),
            bands: vec![],
            anchors: vec![],
        }
    }
}

/// Exact analytical clocks/reference frames, separate from the query clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookProvenance {
    pub publication_revision: u64,
    pub event_at_us: UnixMicros,
    pub received_at_us: UnixMicros,
    pub published_at_us: UnixMicros,
    pub calculated_at_us: UnixMicros,
    pub midpoint: PriceQuotePerBase,
    pub recovery_anchor_midpoint: PriceQuotePerBase,
    pub recovery_anchor_sequence: u64,
    pub fast_window_us: DurationMicros,
}
