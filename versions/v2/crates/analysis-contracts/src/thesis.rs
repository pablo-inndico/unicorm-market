//! Descriptive evidence only: no numerical forecast, confidence or action fields.
use crate::{AnalysisState, BaselineMetric, InputReason, SelectedAnalysisFeatures};
use std::sync::Arc;
use v2_runtime_core::{DurationMicros, SharedSettingsSnapshot, UnixMicros};

pub const THESIS_SCHEMA_VERSION: u16 = 1;
pub const THESIS_POLICY_VERSION: &str = "descriptive-sign-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThesisSign {
    Positive,
    Zero,
    Negative,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThesisAgreement {
    BidHeavyWithBuys,
    AskHeavyWithSells,
    Conflict,
    NoJointDirection,
    Unavailable,
}

/// Supporting/conflicting refer only to the jointly observed book/flow signs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThesisRelation {
    Supporting,
    Conflicting,
    NonDirectional,
    Independent,
    Context,
    Unavailable,
}

/// Native value, source, unit, region and quality stay in selection.metrics[id].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThesisEvidence {
    pub metric: BaselineMetric,
    pub relation: ThesisRelation,
    pub reason: InputReason,
    pub expires_at_us: Option<UnixMicros>,
}

/// Immutable publication; validate against its ORIGINAL request before reuse.
#[derive(Clone, Debug)]
pub struct DescriptiveThesis {
    pub schema_version: u16,
    pub policy_version: &'static str,
    pub settings: SharedSettingsSnapshot,
    pub horizon_us: DurationMicros,
    /// ADVISORY if any independent reading is usable; otherwise UNAVAILABLE.
    pub state: AnalysisState,
    pub agreement: ThesisAgreement,
    /// None is unavailable, distinct from measured Zero (including negative zero).
    pub book_sign: Option<ThesisSign>,
    pub flow_sign: Option<ThesisSign>,
    pub evidence: [ThesisEvidence; 6],
    pub selection: Arc<SelectedAnalysisFeatures>,
    pub assessed_at_us: UnixMicros,
    pub expires_at_us: UnixMicros,
    /// Includes the retained native input, full Settings and shared scratch reserve.
    pub requested_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThesisInvalidation {
    pub metric: Option<BaselineMetric>,
    pub reason: InputReason,
}
