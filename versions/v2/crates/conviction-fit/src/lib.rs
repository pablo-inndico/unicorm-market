//! Walk-forward weights for the families of the conviction
//! (`level-map-conviction` task 4.1). RESEARCH ONLY: nothing here runs in
//! the runtime; a fitted model is used only after it beats the equal
//! family weights on every day it did not see.
//!
//! Definitions:
//! - one row every `ROW_US` of exchange time; its features are, for each
//!   family `f` of `entry-flow::conviction_family`, the mean robust z of
//!   its readings as `entry-flow::Conviction` scores them causally, and
//!   `f * e` with `e = clamp(expansion - 1, -1, 1)` of
//!   `entry-flow::Activity` (the range opening or closing);
//! - target `y = 10^4 ln(mid_(t + H) / mid_t)`, `H = HORIZON_US`;
//! - ridge `beta = (X'X + lambda I)^-1 X'y` on features standardised with
//!   the training rows only (Hoerl and Kennard (1970), Technometrics
//!   12(1));
//! - folds: train on the days before `D`, test on `D`; `lambda` chosen on
//!   the last training day by the same Spearman correlation as the gate.
//!
//! Hypothesis: the families do not deserve equal weights, and which one
//! leads depends on whether the range is opening. Validation: the gate of
//! `walk::Gate` on every test day.
pub mod horizon;
pub mod lanes;
pub mod policy;
pub mod position;
pub mod readings;
pub mod replay;
pub mod report;
pub mod ridge;
pub mod rows;
pub mod score;
pub mod sizes;
pub mod step;
pub mod timed;
pub mod trend;
pub mod walk;
pub mod zones;

/// The families, in feature order.
pub const FAMILIES: [&str; 9] = [
    "levels", "book", "flow", "context", "cross", "location", "roles", "zones", "arrival",
];

/// The family of a reading for the fit: the live family, except the
/// multi-scale zones and the arrival reading of `zones`, kept apart.
#[must_use]
pub fn fit_family(name: &str) -> &str {
    if name.contains("@z") {
        "zones"
    } else if name.contains("@arrival") {
        "arrival"
    } else {
        v2_entry_flow::family(name)
    }
}
/// One row this often.
pub const ROW_US: u64 = 10_000_000;
/// The target's horizon.
pub const HORIZON_US: u64 = 300_000_000;
/// Taker round trip, bps, for the cost-aware result.
pub const ROUND_TRIP_BPS: f64 = 10.0;
