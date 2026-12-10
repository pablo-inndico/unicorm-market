//! One shadow trade as a step-wise state machine. The deterministic
//! scenarios and the live public-data shadow drive this same pipeline.
use crate::entry::{UtilitySource, entry_class};
use crate::{ExitReason, Fault, Session, ShadowVenue, TradeReport};
use v2_execution_economics::{PlanTerms, PositionCostLedger, compute_figures, reconcile};
use v2_risk_contracts::{
    ActionKind, DepthImpact, ExitLeg, ImpactQuery, ImpactSource, LegLiquidity, PlanBuildError,
    PlanFigures, PositionSnapshot, TradeSide, VerdictClass,
};
use v2_risk_engine::{
    LiquidationResponse, ProtectionBook, Tier0Input, Tier0Policy, assess_tier0, is_confirmed_for,
};
use v2_runtime_core::{BasisPoints, DurationMicros, KillSwitch, PriceQuotePerBase, UnixMicros};

pub(crate) const HORIZON_US: u64 = 600_000_000;
/// Assumed liquidation distance at x10 isolated margin, in basis points.
pub(crate) const LIQUIDATION_DISTANCE_BPS: f64 = 1_000.0;
pub(crate) const TIER0: Tier0Policy = Tier0Policy {
    confirmation_deadline_us: 2_000_000,
    liquidation_floor_multiple: 5.0,
    liquidation_response: LiquidationResponse::Exit,
};

/// Market facts at the moment a candidate is assessed.
pub struct EntryView<'a> {
    pub side: TradeSide,
    pub midpoint: PriceQuotePerBase,
    pub spread_bps: Option<BasisPoints>,
    pub book_age_us: Option<DurationMicros>,
    pub book_valid: bool,
    pub impact: &'a dyn ImpactSource,
}

/// One observation of the market while a position is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub now_us: UnixMicros,
    /// Reference (mid or mark) price; `None` when nobody knows it.
    pub mark: Option<PriceQuotePerBase>,
    /// Whether the local process can observe the market.
    pub observable: bool,
    /// Price a resting maker target must be crossed by (the opposite best
    /// quote). `None` uses `mark`.
    pub passive_touch: Option<PriceQuotePerBase>,
    pub spread_bps: Option<BasisPoints>,
    /// Depth impact of closing the whole position as taker right now.
    pub exit_impact: DepthImpact,
}

/// Outcome of offering a candidate to Risk.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per entry attempt; boxing a Copy report buys nothing"
)]
pub enum Opening {
    Opened(Box<OpenTrade>),
    NotOpened(TradeReport),
}

/// An open shadow position with its protection, costs and measurements.
pub struct OpenTrade {
    pub(crate) terms: PlanTerms,
    pub(crate) figures: PlanFigures,
    pub(crate) position: PositionSnapshot,
    pub(crate) costs: PositionCostLedger,
    pub(crate) venue: ShadowVenue,
    pub(crate) book: ProtectionBook,
    pub(crate) report: TradeReport,
    pub(crate) last_tick_us: UnixMicros,
    pub(crate) pending_exit: Option<ExitReason>,
    /// Planned depth impact of buying / selling the position quantity.
    pub(crate) impacts: (DepthImpact, DepthImpact),
    /// The next tick follows a restart: the gap was held without observing.
    pub(crate) resumed: bool,
}

impl OpenTrade {
    /// Builds the plan, asks Entry Risk and, unless vetoed, opens the shadow
    /// position and requests its protective stop. A plan that cannot be
    /// built is an error: nothing is opened on partial costs.
    pub fn open(
        session: &mut Session,
        name: &'static str,
        fault: Fault,
        view: &EntryView<'_>,
    ) -> Result<Opening, PlanBuildError> {
        Self::offer(session, name, fault, view, None)
    }
    /// As `open`, with the net-utility rule bound to `utility`: a candidate
    /// without calibrated probabilities or below the threshold is vetoed.
    pub fn open_with_utility(
        session: &mut Session,
        name: &'static str,
        fault: Fault,
        view: &EntryView<'_>,
        utility: &dyn UtilitySource,
    ) -> Result<Opening, PlanBuildError> {
        Self::offer(session, name, fault, view, Some(utility))
    }
    fn offer(
        session: &mut Session,
        name: &'static str,
        fault: Fault,
        view: &EntryView<'_>,
        utility: Option<&dyn UtilitySource>,
    ) -> Result<Opening, PlanBuildError> {
        let mut terms = session.terms;
        terms.side = view.side;
        terms.origin_midpoint = view.midpoint;
        terms.origin_spread_bps = view.spread_bps;
        let figures = compute_figures(&terms, view.impact)?;
        let decision = entry_class(session, &figures, view, utility);
        let class = decision.class;
        let now_us = session.now_us;
        let mut report = TradeReport::unopened(name, class, &figures, now_us);
        let vetoed = class == VerdictClass::Vetoed;
        report.blocked_by = decision.blocked_by.filter(|_| vetoed);
        // Measurement mode simulates what a limit breaker or the utility rule
        // blocked; it never overrides a safety or data veto, and the veto
        // stays on record.
        report.counterfactual = vetoed
            && !decision.by_other
            && (!decision.by_breaker || session.measure_breakers)
            && (!decision.by_utility || session.measure_utility);
        report.fault = fault;
        if vetoed && !report.counterfactual {
            return Ok(Opening::NotOpened(report));
        }
        let (entry, quantity) = (figures.origin_midpoint, figures.quantity);
        // A taker entry pays half the spread and its depth impact in the fill
        // price; the position keeps the origin midpoint as barrier reference.
        let impact_of = |buys_base| {
            view.impact.taker_impact(ImpactQuery {
                quantity,
                reference_price: entry,
                buys_base,
            })
        };
        let impacts = (impact_of(true), impact_of(false));
        if terms.legs.entry == LegLiquidity::Taker {
            let entry_impact = impact_of(view.side == TradeSide::Long);
            let DepthImpact::Available { quote } = entry_impact else {
                return Err(PlanBuildError::FootprintUnavailable);
            };
            report.impact_quote = quote;
            report.half_spread_quote =
                figures.origin_spread_bps / 2.0 / 10_000.0 * figures.entry_notional_quote;
        }
        let costs = PositionCostLedger::open(terms.fees, quantity, entry, terms.legs.entry)
            .map_err(|_| PlanBuildError::NonFinite)?;
        let mut venue = ShadowVenue::new(fault);
        let mut book = ProtectionBook::new();
        let _ = book.apply(venue.place(now_us, figures.stop.exit_price, quantity));
        let position = PositionSnapshot {
            side: view.side,
            quantity,
            entry_price: entry,
            stop_distance_bps: terms.stop_distance_bps,
            opened_at_us: now_us,
            quantity_changed_at_us: now_us,
            deadline_at_us: now_us + HORIZON_US,
        };
        Ok(Opening::Opened(Box::new(Self {
            terms,
            impacts,
            resumed: false,
            figures,
            position,
            costs,
            venue,
            book,
            report,
            last_tick_us: now_us,
            pending_exit: None,
        })))
    }
    /// Advances the position by one observation. Returns the final report
    /// when the position closed on this tick.
    pub fn step(&mut self, session: &mut Session, tick: &Tick) -> Option<TradeReport> {
        let elapsed = tick.now_us.saturating_sub(self.last_tick_us);
        self.last_tick_us = tick.now_us;
        session.now_us = tick.now_us;
        let (side, entry) = (self.position.side, self.position.entry_price);
        let sign = side.sign();
        if let Some(event) = self.venue.poll(tick.now_us) {
            let _ = self.book.apply(event);
        }
        let r = &mut self.report;
        let blind = !tick.observable || std::mem::take(&mut self.resumed);
        r.held_blind_us += if blind { elapsed } else { 0 };
        if !is_confirmed_for(&self.book.effective(), self.position.quantity) {
            r.unprotected_us += elapsed;
        }
        let late = tick.now_us.saturating_sub(self.position.deadline_at_us);
        r.held_past_deadline_us += elapsed.min(late);
        if let Some(mark) = tick.mark {
            let move_bps = sign * (mark - entry) / entry * 10_000.0;
            r.max_favorable_bps = r.max_favorable_bps.max(move_bps);
            r.max_adverse_bps = r.max_adverse_bps.min(move_bps);
            // A commanded exit that could not be priced fills at the first
            // known price. Venue-side fills need no local observability.
            if let Some(reason) = self.pending_exit {
                return self.close(session, tick, reason, mark, LegLiquidity::Taker);
            }
            if let Some(fill) = self.venue.stop_fill(side, mark) {
                return self.close(
                    session,
                    tick,
                    ExitReason::VenueStop,
                    fill,
                    LegLiquidity::Taker,
                );
            }
            let target = self.figures.target.exit_price;
            if sign * (tick.passive_touch.unwrap_or(mark) - target) >= 0.0 {
                let liquidity = self.figures.legs.target;
                return self.close(session, tick, ExitReason::Target, target, liquidity);
            }
        }
        let input = Tier0Input {
            now_us: tick.now_us,
            kill_switch: KillSwitch::Armed,
            position: self.position,
            protection: self.book.effective(),
            venue_connected: true,
            local_observable: tick.observable,
            trigger_price: tick.mark.filter(|_| tick.observable),
            liquidation_distance_bps: Some(LIQUIDATION_DISTANCE_BPS),
        };
        let decision = assess_tier0(&input, &TIER0)?;
        if decision.kind == ActionKind::HoldUnderProtection {
            return None;
        }
        let reason = ExitReason::Tier0(decision.reason);
        match tick.mark {
            Some(mark) => self.close(session, tick, reason, mark, LegLiquidity::Taker),
            None => {
                self.pending_exit = Some(reason);
                None
            }
        }
    }
    fn close(
        &mut self,
        session: &mut Session,
        tick: &Tick,
        exit: ExitReason,
        price: PriceQuotePerBase,
        liquidity: LegLiquidity,
    ) -> Option<TradeReport> {
        let quantity = self.position.quantity;
        let leg = ExitLeg {
            quantity,
            reference_price: price,
            liquidity,
            spread_bps: tick.spread_bps,
            impact: tick.exit_impact,
        };
        let Ok(exit_cost) = self.costs.record_exit(&leg) else {
            // The exit cost is unknown on this tick: never book it as zero.
            self.pending_exit = Some(exit);
            return None;
        };
        let f = &self.figures;
        let planned = match exit {
            ExitReason::Target => f.target.total_cost_quote,
            ExitReason::VenueStop => f.stop.total_cost_quote,
            _ => f.timeout.cost_at_reference_quote,
        };
        let r = &mut self.report;
        r.exit = exit;
        r.exit_price = price;
        r.closed_at_us = tick.now_us;
        r.holding_us = tick.now_us - self.position.opened_at_us;
        r.gross_quote = self.position.side.sign() * quantity * (price - self.position.entry_price);
        r.exit_liquidity = liquidity;
        r.entry_fee_quote = self.costs.entry_fee_quote();
        r.exit_fee_quote = exit_cost.fee_quote;
        // Entry-side spread and impact were booked at the open, once.
        r.half_spread_quote += exit_cost.half_spread_quote;
        r.impact_quote += exit_cost.impact_quote;
        r.cost_quote = r.entry_fee_quote + r.exit_fee_quote + r.half_spread_quote + r.impact_quote;
        r.net_quote = r.gross_quote - r.cost_quote;
        r.net_bps = r.net_quote / f.entry_notional_quote * 10_000.0;
        r.loss_beyond_plan_quote = (-r.net_quote - f.worst_case_loss_quote).max(0.0);
        r.cost_reconciliation = reconcile(planned, r.cost_quote, f.entry_notional_quote);
        // Limits are updated from the fill, never from the intent. A trade
        // Risk would have blocked is a measurement, not a realized result.
        if !r.counterfactual {
            let by_stop = exit == ExitReason::VenueStop;
            session
                .ledger
                .record_close(tick.now_us, r.net_quote, by_stop, &session.breakers);
        }
        Some(*r)
    }
    pub fn figures(&self) -> &PlanFigures {
        &self.figures
    }
}
