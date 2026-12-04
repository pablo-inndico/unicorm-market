//! Compile the actual production lane with its minimal dependency boundary.
// Compile-only glue for the additive cache extension; old proof bodies are unchanged.
#[path = "../../../crates/runtime-service/src/analysis_provider.rs"]
pub mod analysis_provider;
#[path = "../../../crates/runtime-service/src/book_analysis/cache.rs"]
pub mod cache;
#[path = "../../../crates/runtime-service/src/book_analysis/lane.rs"]
pub mod lane;
#[cfg(test)]
mod lane_spec;
#[cfg(test)]
mod performance_spec;
#[path = "../../../crates/runtime-service/src/book_analysis/projection.rs"]
pub mod projection;
