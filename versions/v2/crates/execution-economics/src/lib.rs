//! Pure execution economics: exit-leg cost, position cost ledger and the
//! atomic candidate cost plan. No I/O, no clock, no venue, no storage.
//!
//! Definition, formulas and sources: `docs/risk-engine/03` (two-layer edge
//! plan, section 9.4). All gross results are measured against the midpoint so
//! the spread is charged once, on taker legs only.
mod depth_impact;
mod exit;
mod ledger;
mod partial;
mod plan_build;
mod plan_math;
mod remaining_utility;
mod routes;
mod utility;

pub use depth_impact::{BookDepthImpact, BookLevel, sweep_impact};
pub use exit::{ExitQuotes, exit_cost, exit_quotes, stop_exit_cost};
pub use ledger::{PositionCostLedger, Reconciliation, reconcile};
pub use partial::{PartialSplit, breakeven_price, split_partial};
pub use plan_build::build_cost_plan;
pub use plan_math::{PlanTerms, compute_figures};
pub use remaining_utility::{
    RemainingOutlook, RemainingTerms, RemainingUtility, remaining_utility,
};
pub use utility::{FirstPassage, UtilityError, expected_net_utility_bps};

#[path = "depth_impact_spec.rs"]
mod depth_impact_spec;
#[path = "exit_spec.rs"]
mod exit_spec;
#[path = "ledger_spec.rs"]
mod ledger_spec;
#[path = "partial_spec.rs"]
mod partial_spec;
#[path = "plan_math_spec.rs"]
mod plan_math_spec;
#[path = "remaining_utility_spec.rs"]
mod remaining_utility_spec;
#[path = "test_support.rs"]
mod test_support;
