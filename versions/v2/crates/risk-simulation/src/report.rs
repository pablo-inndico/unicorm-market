//! Per-trade measurement record (doc 04, section 8).
use v2_execution_economics::Reconciliation;
use v2_risk_contracts::{ActionReason, VerdictClass};
use v2_runtime_core::{BasisPoints, DurationMicros, QuoteAmount};

/// Why the simulated position closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitReason {
    /// Resting maker order at the target filled.
    Target,
    /// The venue-resident stop fired.
    VenueStop,
    /// Tier 0 ordered the close.
    Tier0(ActionReason),
    /// Entry Risk vetoed: no position was opened.
    NotOpened,
}

/// Everything measured for one simulated trade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TradeReport {
    pub name: &'static str,
    /// Risk class of the candidate. The simulation opens the position by
    /// scenario unless Risk vetoes; this is not a decision of the engine.
    pub entry_class: VerdictClass,
    pub exit: ExitReason,
    pub holding_us: DurationMicros,
    pub gross_quote: QuoteAmount,
    pub cost_quote: QuoteAmount,
    pub net_quote: QuoteAmount,
    pub net_bps: BasisPoints,
    pub planned_worst_loss_quote: QuoteAmount,
    /// Realized loss beyond the planned worst case (open risk RA1).
    pub loss_beyond_plan_quote: QuoteAmount,
    pub cost_reconciliation: Reconciliation,
    pub max_favorable_bps: BasisPoints,
    pub max_adverse_bps: BasisPoints,
    pub held_blind_us: DurationMicros,
    pub held_past_deadline_us: DurationMicros,
    pub unprotected_us: DurationMicros,
}
