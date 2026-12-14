//! Compile the actual new attachment and renderer, not private substitutes.
#[path = "../../../crates/console/src/analysis_display.rs"]
pub mod analysis_display;
#[path = "../../../crates/runtime-service/src/analysis_provider.rs"]
pub mod analysis_provider;
#[path = "../../../crates/console/src/analysis_view.rs"]
pub mod analysis_view;
#[path = "../../../crates/runtime-service/src/book_analysis/attachment.rs"]
pub mod attachment;
#[path = "../../../crates/runtime-service/src/book_analysis/cache.rs"]
pub mod cache;
#[path = "../../../crates/runtime-service/src/book_analysis/composition.rs"]
pub mod composition;
#[allow(
    clippy::new_without_default,
    reason = "reuse accepted fixture read-only, without changing its API"
)]
#[path = "../../analysis-composition-proof/src/fixture.rs"]
pub mod fixture;
#[path = "../../../crates/runtime-service/src/book_analysis/lane.rs"]
pub mod lane;
#[allow(
    dead_code,
    reason = "read-only existing formatter includes unrelated market helpers"
)]
#[path = "../../../crates/console/src/market_view_format.rs"]
pub mod market_view_format;
