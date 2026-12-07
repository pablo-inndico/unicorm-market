//! Independent versioned analytical layer.
mod live_study;
pub(crate) use live_study::qualify_procedure_model;
pub use live_study::{
    LiveProcedureReport, LiveProcedureStudy, LiveSlotAudit, LiveStudyState, ProcedureOrigin,
    ProcedureQualification,
};
pub use statistical_study::{
    CalendarBand, CalendarInference, CalendarSupport, calendar_paired_intervals, calendar_support,
};
pub use statistical_study::{LivePairedScore, live_paired_intervals};
mod analyzer;
mod imbalance;
mod persistence;
mod profile;
mod recovery;
pub use analyzer::BookAnalyzer;
mod structure;
pub use imbalance::BookImbalance;
pub use persistence::BookPersistence;
pub use profile::BookProfile;
pub use recovery::BookRecovery;
pub use structure::BookStructure;

mod selection;
pub use selection::{admit_book_publication, select_book_features};

mod baseline_selection;
mod input_admission;
pub use baseline_selection::select_baseline_features;
pub use input_admission::admit_analysis_inputs;

mod baseline_artifact;
mod baseline_estimator;
pub use baseline_artifact::{
    PreparedBaseline, baseline_artifact_identity, baseline_fit_digest, prepare_baseline,
    prepare_shadow_baseline,
};
pub use baseline_estimator::BaselineEstimator;

mod thesis;
pub use thesis::{describe_thesis, validate_descriptive_thesis};

mod explanation;
pub use explanation::{explain_analysis, validate_explanation};

mod composition;
pub use composition::compose_unadmitted;
mod model_composition;
pub use model_composition::compose_with_model;

mod handoff;
pub use handoff::{AnalysisHandoffSnapshot, prepare_analysis_handoff};

mod forward_evaluation;
pub use forward_evaluation::{ForwardEvaluator, score_terminal_return};

mod statistical_study;
pub use statistical_study::{ResearchStudyModel, StatisticalStudy, StudyReport};

mod linear_fit;
pub use linear_fit::{LinearSample, NativeLinearFit, fit_native_linear};
mod adaptive;
pub use adaptive::{
    AdaptiveLearner, AdaptiveRow, AdaptiveRows, CandidateTrial, MODEL_RESERVE_BYTES, ModelLease,
    ModelRegistry, TrainedCandidate, TrialDecision,
};
