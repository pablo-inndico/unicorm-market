//! Restart recovery of an open shadow position from persisted facts.
use crate::trade::HORIZON_US;
use crate::{Fault, OpenTrade, Session, ShadowVenue, TradeReport};
use v2_execution_economics::{PositionCostLedger, compute_figures};
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, PlanBuildError, PositionSnapshot, ProtectionEvent,
    RuleId, RuleOutcome, TradeSide, TriggerPriceKind, VerdictClass,
};
use v2_risk_engine::{ProtectionBook, is_confirmed_for};
use v2_runtime_core::{BaseQuantity, BasisPoints, PriceQuotePerBase, QuoteAmount, UnixMicros};

/// Everything a restarted process needs to resume an open position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenState {
    pub side: TradeSide,
    pub quantity: BaseQuantity,
    pub midpoint: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    pub target_distance_bps: BasisPoints,
    pub stop_distance_bps: BasisPoints,
    pub opened_at_us: UnixMicros,
    pub last_seen_us: UnixMicros,
    /// Depth impact of buying / selling the quantity, as planned at entry.
    pub buy_impact_quote: QuoteAmount,
    pub sell_impact_quote: QuoteAmount,
    pub protection_confirmed: bool,
    pub counterfactual: bool,
    pub fault: Fault,
    pub entry_half_spread_quote: QuoteAmount,
    pub entry_impact_quote: QuoteAmount,
    pub max_favorable_bps: BasisPoints,
    pub max_adverse_bps: BasisPoints,
    pub held_blind_us: u64,
    pub unprotected_us: u64,
}

/// Why a persisted position could not be resumed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecoveryError {
    /// The plan could not be rebuilt from the persisted inputs.
    Plan(PlanBuildError),
    /// The rebuilt plan differs from the persisted position.
    PlanMismatch,
}

const QUANTITY_EPSILON: f64 = 1e-9;

/// Replays the impacts planned at entry; a missing value stays missing.
struct RecordedImpact {
    buy: QuoteAmount,
    sell: QuoteAmount,
}

impl ImpactSource for RecordedImpact {
    fn taker_impact(&self, query: ImpactQuery) -> DepthImpact {
        let quote = if query.buys_base { self.buy } else { self.sell };
        if quote.is_finite() && quote >= 0.0 {
            DepthImpact::Available { quote }
        } else {
            DepthImpact::Unavailable
        }
    }
}

fn quote_or_nan(impact: DepthImpact) -> QuoteAmount {
    match impact {
        DepthImpact::Available { quote } => quote,
        DepthImpact::Unavailable => f64::NAN,
    }
}

impl OpenTrade {
    /// The Entry Risk rule that vetoed this trade, when it is simulated as a
    /// measurement; `None` for a trade Risk allowed.
    pub fn blocked_by(&self) -> Option<(RuleId, RuleOutcome)> {
        self.report.blocked_by
    }
    /// Facts to persist so a restart can resume this position.
    pub fn state(&self) -> OpenState {
        let r = &self.report;
        OpenState {
            side: self.position.side,
            quantity: self.position.quantity,
            midpoint: self.position.entry_price,
            spread_bps: self.figures.origin_spread_bps,
            target_distance_bps: self.terms.target_distance_bps,
            stop_distance_bps: self.terms.stop_distance_bps,
            opened_at_us: self.position.opened_at_us,
            last_seen_us: self.last_tick_us,
            buy_impact_quote: quote_or_nan(self.impacts.0),
            sell_impact_quote: quote_or_nan(self.impacts.1),
            protection_confirmed: is_confirmed_for(&self.book.effective(), self.position.quantity),
            counterfactual: r.counterfactual,
            fault: r.fault,
            entry_half_spread_quote: r.half_spread_quote,
            entry_impact_quote: r.impact_quote,
            max_favorable_bps: r.max_favorable_bps,
            max_adverse_bps: r.max_adverse_bps,
            held_blind_us: r.held_blind_us,
            unprotected_us: r.unprotected_us,
        }
    }
    /// Resumes a persisted position in a new process. The plan is rebuilt
    /// from the persisted inputs and must reproduce the persisted quantity.
    /// Protection that was not confirmed before the stop of the process is
    /// treated as absent, so tier 0 exits on the first tick.
    pub fn recover(
        session: &mut Session,
        name: &'static str,
        state: &OpenState,
    ) -> Result<Box<Self>, RecoveryError> {
        let mut terms = session.terms;
        terms.side = state.side;
        terms.origin_midpoint = state.midpoint;
        terms.origin_spread_bps = Some(state.spread_bps);
        terms.target_distance_bps = state.target_distance_bps;
        terms.stop_distance_bps = state.stop_distance_bps;
        let recorded = RecordedImpact {
            buy: state.buy_impact_quote,
            sell: state.sell_impact_quote,
        };
        let figures = compute_figures(&terms, &recorded).map_err(RecoveryError::Plan)?;
        if (figures.quantity - state.quantity).abs() > QUANTITY_EPSILON {
            return Err(RecoveryError::PlanMismatch);
        }
        let (entry, quantity, opened) = (
            figures.origin_midpoint,
            figures.quantity,
            state.opened_at_us,
        );
        let costs = PositionCostLedger::open(terms.fees, quantity, entry, terms.legs.entry)
            .map_err(|_| RecoveryError::PlanMismatch)?;
        let stop = figures.stop.exit_price;
        let mut book = ProtectionBook::new();
        let venue = if state.protection_confirmed {
            let _ = book.apply(ProtectionEvent::Requested { at_us: opened });
            let _ = book.apply(ProtectionEvent::Acknowledged {
                trigger_price: stop,
                covered_quantity: quantity,
                trigger_kind: TriggerPriceKind::MarkPrice,
                at_us: opened,
            });
            ShadowVenue::resting(stop)
        } else {
            ShadowVenue::new(Fault::Silence)
        };
        let mut report = TradeReport::unopened(name, VerdictClass::Unavailable, &figures, opened);
        report.counterfactual = state.counterfactual;
        report.fault = state.fault;
        report.half_spread_quote = state.entry_half_spread_quote;
        report.impact_quote = state.entry_impact_quote;
        report.max_favorable_bps = state.max_favorable_bps;
        report.max_adverse_bps = state.max_adverse_bps;
        report.held_blind_us = state.held_blind_us;
        report.unprotected_us = state.unprotected_us;
        let position = PositionSnapshot {
            side: state.side,
            quantity,
            entry_price: entry,
            stop_distance_bps: terms.stop_distance_bps,
            opened_at_us: opened,
            quantity_changed_at_us: opened,
            deadline_at_us: opened + HORIZON_US,
        };
        Ok(Box::new(Self {
            terms,
            figures,
            position,
            costs,
            venue,
            book,
            report,
            last_tick_us: state.last_seen_us,
            pending_exit: None,
            impacts: (
                recorded.taker_impact(query(quantity, entry, true)),
                recorded.taker_impact(query(quantity, entry, false)),
            ),
            resumed: true,
        }))
    }
}

fn query(
    quantity: BaseQuantity,
    reference_price: PriceQuotePerBase,
    buys_base: bool,
) -> ImpactQuery {
    ImpactQuery {
        quantity,
        reference_price,
        buys_base,
    }
}
