//! Immutable V2-7 Risk contracts: cost, plan, protection and position types.
//!
//! This crate holds types and identity validation only. Cost arithmetic lives
//! in `v2-execution-economics`; rules and the safety table live in
//! `v2-risk-engine`. Nothing here grants entry or order authority.
mod cost;
mod plan;
mod plan_request;
mod position;
mod protection;
mod risk_verdict;
mod verdict;

pub use cost::{
    CostUnavailable, DepthImpact, ExitLeg, FeeProfileSource, FeeSchedule, ImpactQuery,
    ImpactSource, LegCost, LegLiquidity,
};
pub use plan::{CandidateCostPlan, PlanFigures, PlanValidationError, RouteCost, TimeoutRouteCost};
pub use plan_request::{
    CostPlanRequest, FundingReason, FundingView, InstrumentFilters, LegPolicy, OperatorLimits,
    PlanBuildError, TradeSide,
};
pub use position::{
    ActionKind, ActionReason, ActionUrgency, PositionSnapshot, RiskTier, Tier0Decision,
    Tier1Decision,
};
pub use protection::{ProtectionEvent, ProtectionState, TriggerPriceKind};
pub use risk_verdict::{
    ENTRY_RISK_POLICY_VERSION, EntryAuthority, RiskVerdict, VerdictUnavailable,
    VerdictValidationError,
};
pub use verdict::{
    BreakerPolicy, EntryAssessment, LimitLedgerSnapshot, MissingReason, NetUtilityInput,
    RULE_COUNT, RuleCategory, RuleId, RuleOutcome, VerdictClass, VetoReason,
};

/// Contract schema of every type published by this crate.
pub const RISK_CONTRACT_SCHEMA_VERSION: u16 = 1;
/// Policy identity of the atomic cost plan arithmetic.
pub const COST_PLAN_POLICY_VERSION: &str = "atomic-cost-plan-v1";
