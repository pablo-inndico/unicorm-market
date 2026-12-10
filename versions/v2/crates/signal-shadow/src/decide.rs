//! One candidate: cost plan, probabilities, utility and the Risk verdict.
use crate::{
    Algorithm, Assessment, Calibration, CandidateRow, EmpiricalUtility, PathSpec, Proposal, assess,
    control_advantage,
};
use v2_entry_signals::{Direction, MarketContext};
use v2_execution_economics::{BookDepthImpact, BookLevel, compute_figures};
use v2_operation_settings::OperationSnapshot;
use v2_risk_contracts::TradeSide;
use v2_risk_shadow::{Barriers, BookQuote};
use v2_risk_simulation::{EntryView, Fault, OpenTrade, Opening, Session};
use v2_runtime_core::UnixMicros;

/// Market facts at the moment a candidate is decided.
pub struct MarketView<'a> {
    pub now_us: UnixMicros,
    pub quote: BookQuote,
    pub bids: &'a [BookLevel],
    pub asks: &'a [BookLevel],
    pub barriers: Barriers,
    /// Range, VWAP and trend context at this instant.
    pub context: MarketContext,
    /// The operation settings in force.
    pub settings: &'a OperationSnapshot,
    /// The history still missing, while the system warms up.
    pub warming: Option<&'static str>,
}

/// Which position slots are taken. Real trades and flagged measurements
/// use separate slots, so a measurement never keeps a candidate from Risk.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Slots {
    /// A trade Risk allowed is open: the next candidate is only recorded.
    pub real_open: bool,
    /// A vetoed-and-simulated trade is open: no second one is simulated.
    pub measured_open: bool,
}

/// The record of a decided candidate, its trade if Risk let it open and
/// the virtual path that measures it either way.
pub struct Decided {
    pub row: CandidateRow,
    pub trade: Option<Box<OpenTrade>>,
    pub path: Option<PathSpec>,
}

/// Builds the cost plan, states the probabilities and offers the candidate
/// to Risk. The baseline is only observed; a candidate found while warming
/// up, without advantage over the control or with a busy slot is only
/// recorded: none of them reaches Risk. Nothing here can send an order.
pub fn decide(
    session: &mut Session,
    calibration: &Calibration,
    proposal: &Proposal,
    view: &MarketView<'_>,
    slots: Slots,
) -> Decided {
    let (quote, barriers) = (view.quote, view.barriers);
    let row = CandidateRow {
        at_us: view.now_us,
        algorithm: proposal.algorithm,
        side: proposal.side,
        signal_value: proposal.value,
        signal_detail: proposal.detail.clone(),
        mid: quote.mid,
        spread_bps: quote.spread_bps,
        sigma_bps: barriers.sigma_bps,
        target_bps: barriers.target_bps,
        stop_bps: barriers.stop_bps,
        settings_revision: view.settings.revision(),
        ..CandidateRow::default()
    };
    let direction = match proposal.side {
        TradeSide::Long => Direction::Up,
        TradeSide::Short => Direction::Down,
    };
    let bucket = view.context.bucket(direction, &view.settings.context);
    let row = row.with_context(&view.context, bucket);
    session.now_us = view.now_us;
    session.terms.target_distance_bps = barriers.target_bps;
    session.terms.stop_distance_bps = barriers.stop_bps;
    let mut terms = session.terms;
    terms.side = proposal.side;
    terms.origin_midpoint = quote.mid;
    terms.origin_spread_bps = Some(quote.spread_bps);
    let impact = BookDepthImpact {
        bids: view.bids,
        asks: view.asks,
    };
    let unplanned = |row: CandidateRow, error: String| Decided {
        row: CandidateRow {
            blocked_by: Some(error),
            ..row
        },
        trade: None,
        path: None,
    };
    let figures = match compute_figures(&terms, &impact) {
        Ok(figures) => figures,
        Err(error) => return unplanned(row, format!("{error:?}")),
    };
    let estimated = calibration.estimate(proposal.algorithm, proposal.side, bucket);
    let estimate = estimated.map(|(estimate, _)| estimate);
    let assessment: Option<Assessment> = estimate.and_then(|e| assess(&figures, &e));
    let mut row = row.with_plan(&figures);
    if let Some(assessment) = &assessment {
        row = row.with_assessment(assessment);
        row.probability_basis = estimated.map(|(_, basis)| basis);
    }
    let path = PathSpec::new(
        proposal.algorithm,
        bucket,
        &figures,
        barriers.target_bps,
        barriers.stop_bps,
        view.now_us,
        view.settings,
    );
    let observed = |row: CandidateRow, decision| Decided {
        row: CandidateRow { decision, ..row },
        trade: None,
        path: Some(path),
    };
    if !proposal.algorithm.tradable() {
        return observed(row, "Observed");
    }
    if let Some(missing) = view.warming {
        row.blocked_by = Some(format!("WarmUp {missing}"));
        return observed(row, "Warming");
    }
    if let Some(assessment) = &assessment {
        let control = calibration.estimate(Algorithm::Baseline, proposal.side, bucket);
        let control = control.and_then(|(estimate, _)| assess(&figures, &estimate));
        let verdict = control_advantage(&view.settings.control, assessment, control.as_ref());
        if let Some(advantage) = verdict.advantage() {
            row.control_expected_bps = Some(advantage.control_expected_bps);
            row.advantage_bps = Some(advantage.advantage_bps);
            row.advantage_uncertainty_bps = Some(advantage.uncertainty_bps);
        }
        if let Some(veto) = verdict.veto() {
            row.blocked_by = Some(veto);
            return observed(row, "Vetoed");
        }
    }
    if slots.real_open {
        return observed(row, "Busy");
    }
    let entry = EntryView {
        side: proposal.side,
        midpoint: quote.mid,
        spread_bps: Some(quote.spread_bps),
        book_age_us: Some(quote.age_us),
        book_valid: true,
        impact: &impact,
    };
    let utility = EmpiricalUtility(estimate);
    let name = proposal.algorithm.name();
    // With a measurement already running, a vetoed candidate stays vetoed.
    let modes = (session.measure_utility, session.measure_breakers);
    session.measure_utility &= !slots.measured_open;
    session.measure_breakers &= !slots.measured_open;
    let opening = OpenTrade::open_with_utility(session, name, Fault::None, &entry, &utility);
    (session.measure_utility, session.measure_breakers) = modes;
    match opening {
        Ok(Opening::Opened(trade)) => {
            // A measured trade was vetoed and simulated anyway, flagged.
            let measured = trade.state().counterfactual;
            row.decision = if measured { "Measured" } else { "Opened" };
            row.blocked_by = trade
                .blocked_by()
                .map(|(rule, outcome)| format!("{rule:?} {outcome:?}"));
            Decided {
                row,
                trade: Some(trade),
                path: Some(path),
            }
        }
        Ok(Opening::NotOpened(report)) => {
            row.blocked_by = report
                .blocked_by
                .map(|(rule, outcome)| format!("{rule:?} {outcome:?}"));
            observed(row, "Vetoed")
        }
        Err(error) => unplanned(row, format!("{error:?}")),
    }
}
