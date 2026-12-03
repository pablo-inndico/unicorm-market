//! Independent versioned analytical layer.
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
