//! Vocabulary of the phantom exit policies: the rules compared, the facts
//! of a followed position, its samples and its result.
use v2_risk_contracts::{ActionReason, TradeSide};
use v2_risk_engine::Tier1Policy;
use v2_runtime_core::{BasisPoints, DurationMicros, PriceQuotePerBase};

/// The exit rules compared on the same paths.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PolicyKind {
    /// P0: target, stop and deadline. The acting policy.
    Static,
    /// P1: stop to break-even plus costs after a favourable run.
    Ratchet,
    /// P2: stop trailed below the best price reached.
    Trailing,
    /// P3: leave once the signal's information horizon has passed.
    ThesisStop,
    /// P4: continue-versus-exit rule on the driftless theory (control).
    UtilityPrior,
    /// P5: continue-versus-exit rule on the empirical grid.
    UtilityGrid,
    /// P6: P5 plus staying beyond the target with a partial and a lock.
    Extension,
}

impl PolicyKind {
    pub const ALL: [Self; 7] = [
        Self::Static,
        Self::Ratchet,
        Self::Trailing,
        Self::ThesisStop,
        Self::UtilityPrior,
        Self::UtilityGrid,
        Self::Extension,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Ratchet => "ratchet",
            Self::Trailing => "trailing",
            Self::ThesisStop => "thesis-stop",
            Self::UtilityPrior => "utility-prior",
            Self::UtilityGrid => "utility-grid",
            Self::Extension => "extension",
        }
    }
}

/// Fixed facts of the followed position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTerms {
    pub side: TradeSide,
    pub entry_price: PriceQuotePerBase,
    pub target_bps: BasisPoints,
    pub stop_bps: BasisPoints,
    /// Volatility of the horizon the barriers were scaled with.
    pub sigma_bps: BasisPoints,
    pub horizon_us: DurationMicros,
    pub entry_cost_bps: BasisPoints,
}

/// Cost of each way out at one instant, in basis points of the notional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteCosts {
    /// Resting order at the target.
    pub target_bps: BasisPoints,
    /// Market exit now or at the deadline.
    pub taker_bps: BasisPoints,
    /// Triggered protective stop.
    pub stop_bps: BasisPoints,
}

/// One observation of the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSample {
    pub elapsed_us: DurationMicros,
    /// Signed midpoint return since entry.
    pub return_bps: BasisPoints,
    pub observable: bool,
    /// Whether this sample falls on the supervision cadence. Barriers are
    /// checked on every sample; the economic table only on these.
    pub supervise: bool,
    pub costs: RouteCosts,
}

/// Parameters shared by every phantom, from the operation settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolicyProfile {
    /// Full profile; each policy keeps only the switches it tests.
    pub tier1: Tier1Policy,
    pub risk_aversion: f64,
    pub trail_sigma_multiple: f64,
    /// Information horizon of the signal; `None` while unmeasured.
    pub thesis_horizon_us: Option<DurationMicros>,
    /// Whether the supervision inputs have their history.
    pub warmed: bool,
}

/// How a phantom closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhantomExit {
    Target,
    Stop,
    Deadline,
    Economic(ActionReason),
}

/// Outcome of one policy on one path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhantomResult {
    pub exit: PhantomExit,
    pub elapsed_us: DurationMicros,
    /// Quantity-weighted gross return of every part closed.
    pub gross_bps: BasisPoints,
    /// Gross minus the cost of each exit and of the entry.
    pub net_bps: BasisPoints,
}
