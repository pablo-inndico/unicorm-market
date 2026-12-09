//! Open-position snapshot and the typed tier-0 decision.
use crate::TradeSide;
use v2_runtime_core::{BaseQuantity, BasisPoints, Fraction, PriceQuotePerBase, UnixMicros};

/// Immutable view of the open position read by Position Risk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionSnapshot {
    pub side: TradeSide,
    pub quantity: BaseQuantity,
    pub entry_price: PriceQuotePerBase,
    pub stop_distance_bps: BasisPoints,
    pub opened_at_us: UnixMicros,
    /// Instant of the last fill that changed the open quantity.
    pub quantity_changed_at_us: UnixMicros,
    /// Operation horizon deadline H.
    pub deadline_at_us: UnixMicros,
}

/// Which Position Risk tier produced a decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RiskTier {
    Safety,
    Economic,
}

/// Action vocabulary of Position Risk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActionKind {
    Hold,
    HoldUnderProtection,
    Reduce { fraction: Fraction },
    TakePartialProfit { fraction: Fraction },
    Exit,
    SafetyReduce { fraction: Fraction },
    SafetyExit,
    MoveProtection { price: PriceQuotePerBase },
}

/// Typed reason codes. The console composes text; the hot path formats nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionReason {
    KillSwitch,
    ProtectionNotConfirmed,
    LiquidationDistanceBelowFloor,
    VenueLostWithoutProtection,
    StopTriggered,
    DeadlineReached,
    HoldUnderProtection,
    /// Horizon H passed while blind; the timeout close waits for observability.
    DeadlineDeferredUnderProtection,
}

/// How fast the action must execute.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionUrgency {
    /// Taker, now. Safety, stop and kill-switch exits never use route choice.
    Immediate,
    /// No execution is requested.
    None,
}

/// Allocation-free result of one tier-0 evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier0Decision {
    pub kind: ActionKind,
    pub reason: ActionReason,
    pub urgency: ActionUrgency,
    pub blocks_new_entries: bool,
    pub suspends_economic_tier: bool,
    pub assessed_at_us: UnixMicros,
}

impl Tier0Decision {
    pub const TIER: RiskTier = RiskTier::Safety;
}
