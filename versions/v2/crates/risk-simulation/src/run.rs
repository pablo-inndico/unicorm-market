//! Drives one simulated trade end to end on a fixed 100 ms clock.
use crate::{ExitReason, Scenario, ShadowVenue, TradeReport};
use v2_execution_economics::{PlanTerms, PositionCostLedger, compute_figures, reconcile};
use v2_risk_contracts::{
    ActionKind, BreakerPolicy, DepthImpact, ExitLeg, ImpactQuery, ImpactSource, LegLiquidity,
    PlanBuildError, PlanFigures, PositionSnapshot, RuleId, RuleOutcome, VerdictClass,
};
use v2_risk_engine::{
    EntryRiskContext, LimitLedger, LiquidationResponse, ProtectionBook, Tier0Input, Tier0Policy,
    assess_entry, assess_tier0, is_confirmed_for,
};
use v2_runtime_core::{KillSwitch, UnixMicros};

const STEP_US: u64 = 100_000;
const HORIZON_US: u64 = 600_000_000;
const SPREAD_BPS: f64 = 0.01;
const TIER0: Tier0Policy = Tier0Policy {
    confirmation_deadline_us: 2_000_000,
    liquidation_floor_multiple: 5.0,
    liquidation_response: LiquidationResponse::Exit,
};

struct NoImpact;
impl ImpactSource for NoImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.0 }
    }
}

/// Session state shared by consecutive simulated trades.
pub struct Session {
    pub terms: PlanTerms,
    pub ledger: LimitLedger,
    pub breakers: BreakerPolicy,
    pub now_us: UnixMicros,
}

impl Session {
    pub fn new(terms: PlanTerms, now_us: UnixMicros) -> Self {
        let margin = terms.capital_quote * terms.exposure_fraction;
        Self {
            terms,
            ledger: LimitLedger::restored(margin, now_us),
            breakers: BreakerPolicy::default(),
            now_us,
        }
    }
}

fn entry_class(session: &mut Session, figures: &PlanFigures) -> VerdictClass {
    let context = EntryRiskContext {
        now_us: session.now_us,
        kill_switch: KillSwitch::Armed,
        session_open: true,
        book_age_us: Some(0),
        stale_after_us: 3_000_000,
        book_valid: true,
        spread_bps: Some(SPREAD_BPS),
        max_spread_bps: 10.0,
        cost_plan: Some((figures, Ok(()))),
        limits: session.terms.limits,
        max_notional_quote: session.terms.max_notional_quote,
        stop_distance_bps: session.terms.stop_distance_bps,
        liquidation_distance_bps: Some(1_000.0),
        liquidation_floor_multiple: TIER0.liquidation_floor_multiple,
        open_positions: 0,
        max_concurrent_positions: 1,
        ledger: session.ledger.snapshot(session.now_us),
        breakers: session.breakers,
        path_authority: false,
        net_utility: None,
        minimum_expected_utility_bps: 0.5,
        uncertainty_lambda: 1.0,
    };
    let assessment = assess_entry(&context);
    // The only rule allowed to be missing in simulation is the economic one:
    // calibrated first-passage authority does not exist yet.
    let only_path_missing = RuleId::ALL.into_iter().all(|rule| {
        rule == RuleId::NetUtility
            || !matches!(assessment.outcome(rule), RuleOutcome::NotEvaluated { .. })
    });
    match assessment.class {
        VerdictClass::Unavailable if !only_path_missing => VerdictClass::Vetoed,
        class => class,
    }
}

/// Runs one scenario. A Risk veto leaves the position unopened.
pub fn run_trade(
    session: &mut Session,
    scenario: &Scenario,
) -> Result<TradeReport, PlanBuildError> {
    let mut terms = session.terms;
    terms.side = scenario.side;
    let figures = compute_figures(&terms, &NoImpact)?;
    let class = entry_class(session, &figures);
    let opened_us = session.now_us;
    let mut report = TradeReport {
        name: scenario.name,
        entry_class: class,
        exit: ExitReason::NotOpened,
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
    };
    if class == VerdictClass::Vetoed {
        return Ok(report);
    }
    let sign = scenario.side.sign();
    let (entry, quantity) = (figures.origin_midpoint, figures.quantity);
    let mut costs = PositionCostLedger::open(terms.fees, quantity, entry, terms.legs.entry)
        .map_err(|_| PlanBuildError::NonFinite)?;
    let mut venue = ShadowVenue::new(scenario.fault);
    let mut book = ProtectionBook::new();
    let _ = book.apply(venue.place(opened_us, figures.stop.exit_price, quantity));
    let position = PositionSnapshot {
        side: scenario.side,
        quantity,
        entry_price: entry,
        stop_distance_bps: terms.stop_distance_bps,
        opened_at_us: opened_us,
        quantity_changed_at_us: opened_us,
        deadline_at_us: opened_us + HORIZON_US,
    };
    let (exit, price, liquidity, planned) = loop {
        session.now_us += STEP_US;
        let offset = session.now_us - opened_us;
        let mark = scenario.mark(offset);
        let blind = scenario.is_blind(offset);
        if let Some(event) = venue.poll(session.now_us) {
            let _ = book.apply(event);
        }
        let move_bps = sign * (mark - entry) / entry * 10_000.0;
        report.max_favorable_bps = report.max_favorable_bps.max(move_bps);
        report.max_adverse_bps = report.max_adverse_bps.min(move_bps);
        report.held_blind_us += if blind { STEP_US } else { 0 };
        if !is_confirmed_for(&book.effective(), quantity) {
            report.unprotected_us += STEP_US;
        }
        if offset > HORIZON_US {
            report.held_past_deadline_us += STEP_US;
        }
        // Venue-side fills happen whether or not the local process can see.
        if let Some(fill) = venue.stop_fill(scenario.side, mark) {
            let cost = figures.stop.total_cost_quote;
            break (ExitReason::VenueStop, fill, LegLiquidity::Taker, cost);
        }
        if sign * (mark - figures.target.exit_price) >= 0.0 {
            let (price, cost) = (figures.target.exit_price, figures.target.total_cost_quote);
            break (ExitReason::Target, price, terms.legs.target, cost);
        }
        let input = Tier0Input {
            now_us: session.now_us,
            kill_switch: KillSwitch::Armed,
            position,
            protection: book.effective(),
            venue_connected: true,
            local_observable: !blind,
            trigger_price: (!blind).then_some(mark),
            liquidation_distance_bps: Some(1_000.0),
        };
        if let Some(decision) = assess_tier0(&input, &TIER0) {
            if decision.kind != ActionKind::HoldUnderProtection {
                let cost = figures.timeout.cost_at_reference_quote;
                break (
                    ExitReason::Tier0(decision.reason),
                    mark,
                    LegLiquidity::Taker,
                    cost,
                );
            }
        }
    };
    let fill = costs
        .record_exit(&ExitLeg {
            quantity,
            reference_price: price,
            liquidity,
            spread_bps: Some(SPREAD_BPS),
            impact: DepthImpact::Available { quote: 0.0 },
        })
        .map_err(|_| PlanBuildError::NonFinite)?;
    let _ = fill;
    report.exit = exit;
    report.holding_us = session.now_us - opened_us;
    report.gross_quote = sign * quantity * (price - entry);
    report.cost_quote = costs.realized_cost_quote();
    report.net_quote = report.gross_quote - report.cost_quote;
    report.net_bps = report.net_quote / figures.entry_notional_quote * 10_000.0;
    report.loss_beyond_plan_quote = (-report.net_quote - figures.worst_case_loss_quote).max(0.0);
    report.cost_reconciliation =
        reconcile(planned, report.cost_quote, figures.entry_notional_quote);
    // Limits are updated from the fill, never from the intent.
    let by_stop = exit == ExitReason::VenueStop;
    session
        .ledger
        .record_close(session.now_us, report.net_quote, by_stop, &session.breakers);
    Ok(report)
}
