//! Per-trade measurement record (doc 04, section 8).
use v2_execution_economics::{Reconciliation, reconcile};
use v2_risk_contracts::{ActionReason, PlanFigures, TradeSide, VerdictClass};
use v2_runtime_core::{
    BaseQuantity, BasisPoints, DurationMicros, PriceQuotePerBase, QuoteAmount, UnixMicros,
};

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
    pub side: TradeSide,
    pub quantity: BaseQuantity,
    pub entry_price: PriceQuotePerBase,
    pub exit_price: PriceQuotePerBase,
    pub opened_at_us: UnixMicros,
    pub closed_at_us: UnixMicros,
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

impl TradeReport {
    /// Record of a candidate before (or without) any fill.
    pub(crate) fn unopened(
        name: &'static str,
        entry_class: VerdictClass,
        figures: &PlanFigures,
        now_us: UnixMicros,
    ) -> Self {
        Self {
            name,
            entry_class,
            exit: ExitReason::NotOpened,
            side: figures.side,
            quantity: figures.quantity,
            entry_price: figures.origin_midpoint,
            exit_price: 0.0,
            opened_at_us: now_us,
            closed_at_us: now_us,
            holding_us: 0,
            gross_quote: 0.0,
            cost_quote: 0.0,
            net_quote: 0.0,
            net_bps: 0.0,
            planned_worst_loss_quote: figures.worst_case_loss_quote,
            loss_beyond_plan_quote: 0.0,
            cost_reconciliation: reconcile(0.0, 0.0, 0.0),
            max_favorable_bps: 0.0,
            max_adverse_bps: 0.0,
            held_blind_us: 0,
            held_past_deadline_us: 0,
            unprotected_us: 0,
        }
    }
}
