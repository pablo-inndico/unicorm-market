//! Versioned read-only contracts between the data foundation and analysis.
#[cfg(feature = "operator-wire")]
pub mod analysis_channel;
mod book;
mod footprint;
mod imbalance;
mod input;
#[cfg(feature = "operator-wire")]
pub mod operator_adaptive;
#[cfg(feature = "operator-wire")]
pub mod operator_book;
pub use footprint::{identity_heap, market_lease_bytes};
mod persistence;
mod recovery;
mod snapshot;
pub use snapshot::BookAnalysisSnapshot;
mod structure;
pub use book::{BookIdentity, BookReason, DepthBand, DepthProfile, Reading};
pub use imbalance::BandImbalance;
pub use input::{AdmittedBook, AnalysisError, BookInput};
pub use persistence::{BookSide, PersistenceSnapshot, PricePersistence};
pub use recovery::{
    ObservedChanges, RecoveryBand, RecoveryEpisode, RecoverySnapshot, RecoveryState,
};
pub use structure::{BandStructure, BookStructureSnapshot, InteriorGap, LargestLevel};

/// Distinct analytical schema; does not allocate market-observation metric IDs.
pub const BOOK_ANALYSIS_SCHEMA_VERSION: u16 = 1;

mod features;
pub use features::*;

mod baseline;
mod sampled_context;
pub use sampled_context::*;
mod baseline_input;
mod baseline_model;
pub use baseline::*;
pub use baseline_input::*;
pub use baseline_model::*;

mod baseline_memory;

mod baseline_result;

mod baseline_artifact;
pub use baseline_artifact::*;

mod artifact_request;

mod thesis;
pub use thesis::*;

mod opportunity;
pub use opportunity::*;

mod explanation;
pub use explanation::*;
#[cfg(feature = "operator-wire")]
pub mod operator_explanation;

mod composition;
pub use composition::*;

mod payoff;
pub use payoff::*;

mod handoff;
pub use handoff::*;

mod evaluation;
pub use evaluation::*;

mod study;
pub use study::*;
mod adaptive;
pub use adaptive::*;
