//! Borrowed, immutable inputs of one Entry Risk assessment.
use v2_risk_contracts::{
    BreakerPolicy, LimitLedgerSnapshot, NetUtilityInput, OperatorLimits, PlanFigures,
    PlanValidationError,
};
use v2_runtime_core::{BasisPoints, DurationMicros, KillSwitch, QuoteAmount, UnixMicros};

/// Everything the entry rules may read. Rules hold no state and read no clock.
#[derive(Clone, Copy, Debug)]
pub struct EntryRiskContext<'a> {
    pub now_us: UnixMicros,
    pub kill_switch: KillSwitch,
    pub session_open: bool,
    /// Age of the canonical book; `None` when its owner cannot state it.
    pub book_age_us: Option<DurationMicros>,
    pub stale_after_us: DurationMicros,
    pub book_valid: bool,
    pub spread_bps: Option<BasisPoints>,
    pub max_spread_bps: BasisPoints,
    /// Plan figures and the result of `plan.validate(...)` by the caller.
    pub cost_plan: Option<(&'a PlanFigures, Result<(), PlanValidationError>)>,
    pub limits: OperatorLimits,
    pub max_notional_quote: QuoteAmount,
    pub stop_distance_bps: BasisPoints,
    pub liquidation_distance_bps: Option<BasisPoints>,
    pub liquidation_floor_multiple: f64,
    pub open_positions: u32,
    pub max_concurrent_positions: u32,
    pub ledger: LimitLedgerSnapshot,
    pub breakers: BreakerPolicy,
    /// Calibrated first-passage authority. Absent until V2-6 admits a model.
    pub path_authority: bool,
    /// Computed by Economics from calibrated probabilities; never by Risk.
    pub net_utility: Option<NetUtilityInput>,
    /// Materiality threshold (`minimum_expected_utility_bps` of Settings).
    pub minimum_expected_utility_bps: BasisPoints,
    /// Versioned policy coefficient of the uncertainty penalty.
    pub uncertainty_lambda: f64,
}
