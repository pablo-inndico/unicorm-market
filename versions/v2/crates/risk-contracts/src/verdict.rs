//! Entry Risk vocabulary: rule identities, typed outcomes and the verdict class.
use crate::PlanValidationError;
use v2_runtime_core::{BasisPoints, Fraction, QuoteAmount, UnixMicros};

/// Stable identity of every entry rule. Order is the outcome-table order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleId {
    KillSwitch,
    Session,
    StaleData,
    BookValidity,
    Spread,
    CostPlanValidity,
    LossBudget,
    LeverageCap,
    MarginRange,
    NotionalCap,
    LiquidationDistance,
    Concentration,
    DailyBreaker,
    WeeklyBreaker,
    ReconciliationBreaker,
    NetUtility,
    RewardRisk,
}

/// Number of rules; the outcome table has exactly this size.
pub const RULE_COUNT: usize = 17;

/// What a rule is allowed to do.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleCategory {
    Safety,
    Budget,
    Economic,
    Diagnostic,
}

impl RuleId {
    pub const ALL: [Self; RULE_COUNT] = [
        Self::KillSwitch,
        Self::Session,
        Self::StaleData,
        Self::BookValidity,
        Self::Spread,
        Self::CostPlanValidity,
        Self::LossBudget,
        Self::LeverageCap,
        Self::MarginRange,
        Self::NotionalCap,
        Self::LiquidationDistance,
        Self::Concentration,
        Self::DailyBreaker,
        Self::WeeklyBreaker,
        Self::ReconciliationBreaker,
        Self::NetUtility,
        Self::RewardRisk,
    ];
    /// Position of the rule in the outcome table.
    #[must_use]
    pub fn index(self) -> usize {
        self as usize
    }
    #[must_use]
    pub fn category(self) -> RuleCategory {
        match self {
            Self::KillSwitch
            | Self::Session
            | Self::StaleData
            | Self::BookValidity
            | Self::Spread => RuleCategory::Safety,
            Self::NetUtility => RuleCategory::Economic,
            Self::RewardRisk => RuleCategory::Diagnostic,
            _ => RuleCategory::Budget,
        }
    }
}

/// Typed veto codes. The console composes the text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VetoReason {
    KillSwitchNotArmed,
    SessionClosed,
    DataStale,
    BookInvalid,
    SpreadAboveLimit,
    CostPlanInvalid(PlanValidationError),
    LossAboveBudget,
    LeverageAboveCap,
    MarginOutOfRange,
    NotionalAboveCap,
    LiquidationTooClose,
    PositionLimitReached,
    LedgerNotRestored,
    DailyStopCount,
    DailyLossLimit,
    WeeklyLossLimit,
    ReconciliationDiverged,
    UtilityBelowThreshold,
}

/// Why a rule could not be evaluated. This is never an `Allow`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingReason {
    BookAgeUnknown,
    SpreadUnknown,
    CostPlanMissing,
    LiquidationDistanceUnknown,
    MissingPathAuthority,
    UtilityUnknown,
}

/// Economics' expected net utility and the uncertainty Risk discounts once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetUtilityInput {
    pub expected_bps: BasisPoints,
    /// Width-based uncertainty of the calibrated forecast, in basis points.
    pub uncertainty_bps: BasisPoints,
}

/// Result of one rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RuleOutcome {
    Allow,
    Reduce {
        scale: Fraction,
    },
    Veto {
        reason: VetoReason,
    },
    NotEvaluated {
        reason: MissingReason,
    },
    /// Diagnostic value. It never vetoes and never approves.
    Informed {
        value: f64,
    },
}

/// Risk class of one candidate. `Approved` means only "Risk does not veto":
/// it is not entry permission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VerdictClass {
    Approved { scale: Fraction },
    Vetoed,
    Unavailable,
}

/// Complete rule table of one assessment. Every rule is always present.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntryAssessment {
    pub outcomes: [RuleOutcome; RULE_COUNT],
    pub class: VerdictClass,
    pub assessed_at_us: UnixMicros,
}

impl EntryAssessment {
    #[must_use]
    pub fn outcome(&self, rule: RuleId) -> RuleOutcome {
        self.outcomes[rule.index()]
    }
}

/// Immutable view of the limit ledger read by the breaker rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitLedgerSnapshot {
    /// False when the ledger could not be restored for the current period.
    pub restored: bool,
    pub day_stops: u32,
    pub day_realized_quote: QuoteAmount,
    pub week_realized_quote: QuoteAmount,
    /// Per-trade margin of the session Settings; base of the loss percentages.
    pub reference_margin_quote: QuoteAmount,
    /// Weekly stop latched until an explicit operator reset.
    pub weekly_latched: bool,
    pub reconciliation_open: bool,
}

/// Operator breaker thresholds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakerPolicy {
    pub daily_stop_limit: u32,
    pub daily_loss_fraction: Fraction,
    pub weekly_loss_fraction: Fraction,
}

impl Default for BreakerPolicy {
    /// Operator-stated: 3 stops or -7 % of margin per day, -15 % per week.
    fn default() -> Self {
        Self {
            daily_stop_limit: 3,
            daily_loss_fraction: 0.07,
            weekly_loss_fraction: 0.15,
        }
    }
}
