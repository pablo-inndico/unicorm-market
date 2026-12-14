//! Compact research-only temporal contracts. No predictive admission or runtime authority.
use crate::{InputReason, TerminalEstimate};
use v2_runtime_core::{BasisPoints, SharedSettingsSnapshot, UnixMicros};
pub const FORWARD_EVALUATION_SCHEMA_VERSION: u16 = 1;
pub const MAX_EVALUATION_ROWS: usize = 4096;
pub const MAX_EVALUATION_BYTES: usize = 16 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvaluationWindow {
    pub start_us: UnixMicros,
    /// Exclusive. Label intervals touching this boundary are conservatively purged.
    pub end_us: UnixMicros,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationPhase {
    Fit,
    Calibration,
    Test,
}
#[derive(Clone, Debug)]
pub struct ForwardEvaluationPlan {
    pub schema_version: u16,
    pub settings: SharedSettingsSnapshot,
    pub fit: EvaluationWindow,
    pub calibration: EvaluationWindow,
    pub test: EvaluationWindow,
    pub max_rows: usize,
    /// Whole research evaluator remainder, not another online analysis pool.
    pub available_bytes: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationError {
    Contract(InputReason),
    ClockReversed,
    OutsideWindow,
    DuplicateOrigin,
    NotMature,
    WrongPhase,
    ModelAlreadyPinned,
    Excluded(EvaluationExclusion),
}
impl From<InputReason> for EvaluationError {
    fn from(reason: InputReason) -> Self {
        Self::Contract(reason)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationExclusion {
    BoundaryOverlap,
    HeldOutOverlap,
    MissingEndpoint,
    StaleEndpoint,
    InvalidSource(InputReason),
    NonFinite,
}
/// Compact native reference. Route is pinned once by the evaluator, not copied per row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluationReference {
    pub midpoint: v2_runtime_core::PriceQuotePerBase,
    pub generation: u64,
    pub sequence: u64,
    pub publication_revision: u64,
    pub event_at_us: UnixMicros,
    pub received_at_us: UnixMicros,
    pub calculated_at_us: UnixMicros,
    pub published_at_us: UnixMicros,
    /// When this evaluator actually saw the reference; never supplied by the sample.
    pub observed_at_us: UnixMicros,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluationScores {
    pub pinball_bps: [BasisPoints; 3],
    pub mean_pinball_bps: BasisPoints,
    pub covered: bool,
    pub width_bps: BasisPoints,
    pub interval_score_bps: BasisPoints,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluationOutcome {
    pub return_bps: BasisPoints,
    pub endpoint_age_us: u64,
    pub scores: Option<EvaluationScores>,
    /// Scoring failure never removes a valid realized label or becomes zero loss.
    pub score_reason: Option<InputReason>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvaluationLabelState {
    Pending,
    Matured(EvaluationOutcome),
    Excluded(EvaluationExclusion),
}
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationRow {
    pub phase: EvaluationPhase,
    pub origin_us: UnixMicros,
    pub deadline_us: UnixMicros,
    pub origin: EvaluationReference,
    pub forecast: Option<TerminalEstimate>,
    pub endpoint: Option<EvaluationReference>,
    pub state: EvaluationLabelState,
}
