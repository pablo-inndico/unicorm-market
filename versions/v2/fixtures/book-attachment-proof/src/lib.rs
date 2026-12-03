//! Compile the actual production lane with its minimal dependency boundary.
#[path = "../../../crates/runtime-service/src/book_analysis/lane.rs"]
pub mod lane;
#[cfg(test)]
mod lane_spec;
#[cfg(test)]
mod performance_spec;
#[path = "../../../crates/runtime-service/src/book_analysis/projection.rs"]
pub mod projection;
