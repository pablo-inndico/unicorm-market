//! Drives one deterministic scenario on a fixed 100 ms clock.
use crate::HoldPolicy;
use crate::{EntryView, OpenTrade, Opening, Scenario, Tick, TradeReport};
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::{BreakerPolicy, DepthImpact, ImpactQuery, ImpactSource, PlanBuildError};
use v2_risk_engine::LimitLedger;
use v2_runtime_core::UnixMicros;

const STEP_US: u64 = 100_000;
const SPREAD_BPS: f64 = 0.01;

struct NoImpact;
impl ImpactSource for NoImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.0 }
    }
}

/// Session state shared by consecutive shadow trades.
pub struct Session {
    pub terms: PlanTerms,
    pub ledger: LimitLedger,
    pub breakers: BreakerPolicy,
    pub now_us: UnixMicros,
    /// Measurement mode: a candidate blocked only by limit breakers is still
    /// simulated, flagged counterfactual, and never moves the real limits.
    pub measure_breakers: bool,
    /// As `measure_breakers`, for a candidate the net-utility rule blocked.
    pub measure_utility: bool,
    /// Holding horizon and protection deadline of every position.
    pub hold: HoldPolicy,
}

impl Session {
    pub fn new(terms: PlanTerms, now_us: UnixMicros) -> Self {
        let margin = terms.capital_quote * terms.exposure_fraction;
        Self {
            terms,
            ledger: LimitLedger::restored(margin, now_us),
            breakers: BreakerPolicy::default(),
            now_us,
            measure_breakers: false,
            measure_utility: false,
            hold: HoldPolicy::REFERENCE,
        }
    }
}

/// Runs one scenario. A Risk veto leaves the position unopened.
pub fn run_trade(
    session: &mut Session,
    scenario: &Scenario,
) -> Result<TradeReport, PlanBuildError> {
    let view = EntryView {
        side: scenario.side,
        midpoint: scenario.mark(0),
        spread_bps: Some(SPREAD_BPS),
        book_age_us: Some(0),
        book_valid: true,
        impact: &NoImpact,
    };
    let mut trade = match OpenTrade::open(session, scenario.name, scenario.fault, &view)? {
        Opening::Opened(trade) => trade,
        Opening::NotOpened(report) => return Ok(report),
    };
    let opened_us = session.now_us;
    loop {
        let now_us = session.now_us + STEP_US;
        let offset = now_us - opened_us;
        let tick = Tick {
            now_us,
            mark: Some(scenario.mark(offset)),
            observable: !scenario.is_blind(offset),
            passive_touch: None,
            spread_bps: Some(SPREAD_BPS),
            exit_impact: DepthImpact::Available { quote: 0.0 },
        };
        if let Some(report) = trade.step(session, &tick) {
            return Ok(report);
        }
    }
}
