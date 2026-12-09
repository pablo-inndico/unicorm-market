//! Inputs and failure vocabulary of the atomic cost plan.
use crate::{FeeSchedule, ImpactSource, LegLiquidity};
use std::sync::Arc;
use v2_analysis_contracts::BarrierIntent;
use v2_runtime_core::{
    BaseQuantity, Fraction, LeverageMultiple, QuoteAmount, Ratio, SharedSettingsSnapshot,
    UnixMicros,
};

/// Direction of the candidate position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeSide {
    Long,
    Short,
}

impl TradeSide {
    /// +1 for long, -1 for short.
    #[must_use]
    pub fn sign(self) -> f64 {
        match self {
            Self::Long => 1.0,
            Self::Short => -1.0,
        }
    }
}

/// Declared liquidity of the configurable legs. The stop leg is always taker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegPolicy {
    pub entry: LegLiquidity,
    pub target: LegLiquidity,
    pub timeout: LegLiquidity,
}

impl Default for LegPolicy {
    fn default() -> Self {
        Self {
            entry: LegLiquidity::Maker,
            target: LegLiquidity::Maker,
            timeout: LegLiquidity::Taker,
        }
    }
}

/// Venue instrument filters, read through the instrument-metadata port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstrumentFilters {
    pub quantity_step: BaseQuantity,
    pub min_quantity: BaseQuantity,
    pub min_notional_quote: QuoteAmount,
}

/// Operator hard limits no model output can move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OperatorLimits {
    pub min_margin_quote: QuoteAmount,
    pub max_margin_quote: QuoteAmount,
    pub max_leverage: LeverageMultiple,
    /// Per-trade loss cap as a fraction of the margin.
    pub margin_loss_fraction: Fraction,
}

impl Default for OperatorLimits {
    /// Operator-stated limits: margin 100-500 USDT, leverage x10, 2.5 % of margin.
    fn default() -> Self {
        Self {
            min_margin_quote: 100.0,
            max_margin_quote: 500.0,
            max_leverage: 10.0,
            margin_loss_fraction: 0.025,
        }
    }
}

/// Funding owner's view for the interval from origin to deadline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FundingView {
    /// Next funding mark and, when the owner has it, the rate applied there.
    NextMark {
        at_us: UnixMicros,
        rate: Option<Ratio>,
    },
    /// The owner cannot say when the next mark is.
    Unknown,
}

/// Why the funding component has its value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FundingReason {
    NotCrossed,
    Crossed,
}

/// Everything the builder may read. It reads nothing else.
pub struct CostPlanRequest<'a> {
    pub settings: SharedSettingsSnapshot,
    pub intent: Arc<BarrierIntent>,
    /// Risk size scale in (0, 1]. It can only reduce.
    pub size_scale: Fraction,
    /// Temporary explicit input until the Settings fee fields exist (decision D1).
    pub fees: FeeSchedule,
    pub legs: LegPolicy,
    pub limits: OperatorLimits,
    pub filters: Option<InstrumentFilters>,
    pub funding: FundingView,
    pub impact: &'a dyn ImpactSource,
    pub now_us: UnixMicros,
    pub available_bytes: usize,
}

/// Typed reason the plan was not built. A partial plan does not exist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanBuildError {
    MissingCapital,
    MissingFeeSchedule,
    FeeScheduleUnverified,
    BelowVenueMinimum,
    LeverageAboveCap,
    MarginOutOfRange,
    FootprintUnavailable,
    SpreadUnavailable,
    FundingUnavailable,
    InstrumentFiltersUnavailable,
    InvalidIntent,
    ForeignSettings,
    InvalidSizeScale,
    LossBudgetExceeded,
    CapacityExceeded,
    NonFinite,
}
