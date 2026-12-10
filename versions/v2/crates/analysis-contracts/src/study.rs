//! Frozen research protocol. A research disposition is NEVER predictive admission.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{BasisPoints, DurationMicros, Fraction, SharedSettingsSnapshot, UnixMicros};
pub const STUDY_FIT_ROWS: usize = 128;
pub const STUDY_CALIBRATION_ROWS: usize = 128;
pub const STUDY_TEST_ROWS: [usize; 3] = [166, 167, 167];
pub const STUDY_BOOTSTRAP_REPLICATES: usize = 1000;
pub const STUDY_BLOCK_LENGTH: usize = 10;
pub const STUDY_POLICY_VERSION: &str = "b0-b1-c1-ridge-study-v1";
pub const STUDY_BOOTSTRAP_SEED: u64 = 0x517cc1b727220a95;
mod live_clock;
pub use live_clock::*;
mod sampled_clock;
pub use sampled_clock::SAMPLED_LIVE_STUDY_VERSION;
mod calendar_clock;
pub use calendar_clock::*;
#[derive(Debug)]
pub struct FrozenStudyProtocol {
    timeline: ForwardEvaluationPlan,
    blocks: [EvaluationWindow; 3],
    stride_us: DurationMicros,
    version: &'static str,
}
impl FrozenStudyProtocol {
    pub fn v1(
        settings: SharedSettingsSnapshot,
        start: UnixMicros,
        available_bytes: usize,
    ) -> Result<Arc<Self>, InputReason> {
        let stride = settings
            .candidate()
            .operation_horizon_us
            .checked_add(settings.operation_profile().policy.decision_cadence_us)
            .ok_or(InputReason::OutOfRange)?;
        let end = |t: u64, n: usize| {
            stride
                .checked_mul(n as u64)
                .and_then(|v| t.checked_add(v))
                .ok_or(InputReason::OutOfRange)
        };
        let fit = EvaluationWindow {
            start_us: start,
            end_us: end(start, STUDY_FIT_ROWS)?,
        };
        let cal = EvaluationWindow {
            start_us: fit.end_us,
            end_us: end(fit.end_us, STUDY_CALIBRATION_ROWS)?,
        };
        let mut t = cal.end_us;
        let mut blocks = [cal; 3];
        for (b, n) in blocks.iter_mut().zip(STUDY_TEST_ROWS) {
            *b = EvaluationWindow {
                start_us: t,
                end_us: end(t, n)?,
            };
            t = b.end_us;
        }
        Ok(Arc::new(Self {
            timeline: ForwardEvaluationPlan {
                schema_version: 1,
                settings,
                fit,
                calibration: cal,
                test: EvaluationWindow {
                    start_us: cal.end_us,
                    end_us: t,
                },
                max_rows: MAX_EVALUATION_ROWS,
                available_bytes: available_bytes.min(MAX_EVALUATION_BYTES),
            },
            blocks,
            stride_us: stride,
            version: STUDY_POLICY_VERSION,
        }))
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.timeline.settings
    }
    pub fn timeline(&self) -> &ForwardEvaluationPlan {
        &self.timeline
    }
    pub fn test_blocks(&self) -> &[EvaluationWindow; 3] {
        &self.blocks
    }
    pub fn origin_stride_us(&self) -> DurationMicros {
        self.stride_us
    }
    pub fn policy_version(&self) -> &'static str {
        self.version
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum StudyVariant {
    B0,
    B1,
    C1,
    NoBook,
    NoVolatility,
    NoExecutedFlow,
    NoLiquidity,
}
pub const STUDY_VARIANTS: [StudyVariant; 7] = [
    StudyVariant::B0,
    StudyVariant::B1,
    StudyVariant::C1,
    StudyVariant::NoBook,
    StudyVariant::NoVolatility,
    StudyVariant::NoExecutedFlow,
    StudyVariant::NoLiquidity,
];
impl StudyVariant {
    pub fn primary_model(self) -> BaselineModel {
        match self {
            Self::B0 => BaselineModel::B0,
            Self::B1 => BaselineModel::B1,
            _ => BaselineModel::C1,
        }
    }
    pub fn mask(self) -> [bool; 6] {
        match self {
            Self::B0 => [false; 6],
            Self::B1 => [true, true, true, true, false, false],
            Self::C1 => [true; 6],
            Self::NoBook => [false, false, true, true, true, true],
            Self::NoVolatility => [true, true, false, false, true, true],
            Self::NoExecutedFlow => [true, true, true, true, false, true],
            Self::NoLiquidity => [true, true, true, true, true, false],
        }
    }
    pub fn diagnostic_only(self) -> bool {
        (self as usize) >= 3
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResearchDisposition {
    AcceptedForResearch,
    Rejected,
    Inconclusive,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StudyReason {
    Passed,
    InsufficientFit,
    InsufficientCalibration,
    InsufficientTest,
    UnsupportedDependence,
    ZeroComparatorLoss,
    NoImprovement,
    PoorCoverage,
    NumericalFailure,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StudyError {
    Input(InputReason),
    Evaluation(EvaluationError),
    AlreadySealed,
    SealWindow,
    NotReady,
}
impl From<InputReason> for StudyError {
    fn from(r: InputReason) -> Self {
        Self::Input(r)
    }
}
impl From<EvaluationError> for StudyError {
    fn from(r: EvaluationError) -> Self {
        Self::Evaluation(r)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudySourceStamp {
    pub route_sha256: [u8; 32],
    pub generation: u64,
    pub sequence: u64,
    pub publication_revision: u64,
    pub event_at_us: UnixMicros,
    pub received_at_us: UnixMicros,
    pub calculated_at_us: UnixMicros,
    pub published_at_us: UnixMicros,
}
#[derive(Clone, Debug)]
pub struct StudyRecord {
    pub timeline_index: usize,
    pub features: [Option<FeatureScalar>; 6],
    pub input_reasons: [InputReason; 6],
    pub scopes: [Option<NativeMetricScope>; 6],
    pub provenance: [Option<StudySourceStamp>; 3],
    pub eligible: [bool; 3],
    pub model_reasons: [InputReason; 3],
    pub predictions: [Option<TerminalEstimate>; 7],
    /// 0=fast<=slow volatility;1=fast>slow; None=unavailable native context.
    pub context_stratum: Option<usize>,
}
#[derive(Clone, Debug, Default)]
pub struct StudyCounts {
    pub recorded: usize,
    pub rejected_origins: usize,
    pub excluded_labels: usize,
    pub pending_labels: usize,
    pub missing_inputs: [usize; 6],
    pub b1_eligible: usize,
    pub c1_eligible: usize,
    pub used_fit: usize,
    pub used_calibration: usize,
    pub matched_test: usize,
    pub per_test_block: [usize; 3],
    pub missing_predictions: usize,
    pub score_failures: usize,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct StudyScoreSummary {
    pub count: usize,
    pub mean_pinball_bps: Option<BasisPoints>,
    pub coverage: Option<Fraction>,
    pub mean_width_bps: Option<BasisPoints>,
    pub mean_interval_score_bps: Option<BasisPoints>,
}
#[derive(Clone, Debug)]
pub struct StudyModelMetrics {
    pub count: usize,
    pub mean_pinball_bps: BasisPoints,
    pub coverage: Fraction,
    pub mean_width_bps: BasisPoints,
    pub mean_interval_score_bps: BasisPoints,
    pub blocks: [StudyScoreSummary; 3],
    pub strata: [StudyScoreSummary; 2],
}
#[derive(Clone, Copy, Debug)]
pub struct StudyImprovementInterval {
    pub lower_bps: BasisPoints,
    pub upper_bps: BasisPoints,
}
#[derive(Clone, Copy, Debug)]
pub struct StudyCoverageInterval {
    pub lower_fraction: Fraction,
    pub upper_fraction: Fraction,
}
