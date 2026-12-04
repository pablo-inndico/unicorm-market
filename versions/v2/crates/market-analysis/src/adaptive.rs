//! Bounded periodic research adaptation above the immutable native interfaces.
use crate::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{BasisPoints, SharedSettingsSnapshot, UnixMicros};
mod learner;
mod registry;
mod rows;
mod training;
mod trial;
pub use learner::AdaptiveLearner;
pub use registry::{MODEL_RESERVE_BYTES, ModelLease, ModelRegistry};
pub use rows::{AdaptiveRow, AdaptiveRows};
pub use training::TrainedCandidate;
pub use trial::{CandidateTrial, TrialDecision};
