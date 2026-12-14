//! New integration proofs import the actual production modules.
#[path = "../../../crates/runtime-service/src/analysis_provider.rs"]
pub mod analysis_provider;
#[path = "../../../crates/runtime-service/src/book_analysis/cache.rs"]
pub mod cache;
#[path = "../../../crates/runtime-service/src/book_analysis/composition.rs"]
pub mod composition;
#[cfg(test)]
mod fixture;
#[path = "../../../crates/runtime-service/src/book_analysis/lane.rs"]
pub mod lane;
#[cfg(test)]
mod review_spec;
#[cfg(test)]
mod spec;
