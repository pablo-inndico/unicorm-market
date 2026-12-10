#![cfg(test)]
use crate::{
    EntryView, ExitReason, Fault, OpenTrade, Opening, Session, Tick, UtilitySource, reference_terms,
};
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, MissingReason, NetUtilityInput,
    PlanFigures, RuleId, RuleOutcome, TradeSide, VetoReason,
};

const T0: u64 = 20_796 * 86_400_000_000;
const IMPACT: DepthImpact = DepthImpact::Available { quote: 0.03 };

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        IMPACT
    }
}

/// Economics double: a fixed utility, or none while uncalibrated.
struct Utility(Option<(f64, f64)>);
impl UtilitySource for Utility {
    fn net_utility(&self, _figures: &PlanFigures) -> Option<NetUtilityInput> {
        self.0
            .map(|(expected_bps, uncertainty_bps)| NetUtilityInput {
                expected_bps,
                uncertainty_bps,
            })
    }
}

fn session() -> Session {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    Session::new(terms, T0)
}

fn offer(session: &mut Session, utility: &Utility, book_age_us: u64) -> Opening {
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(book_age_us),
        book_valid: true,
        impact: &Fixed,
    };
    OpenTrade::open_with_utility(session, "signal", Fault::None, &view, utility).unwrap()
}

fn blocked_by(opening: Opening) -> (RuleId, RuleOutcome) {
    match opening {
        Opening::NotOpened(report) => report.blocked_by.unwrap(),
        Opening::Opened(_) => panic!("opened"),
    }
}

#[test]
fn a_utility_above_the_threshold_opens_a_real_trade() {
    // Threshold: 0.5 bps materiality + 1.0 x 1.0 bps uncertainty.
    let opening = offer(&mut session(), &Utility(Some((1.6, 1.0))), 1_000);
    let Opening::Opened(trade) = opening else {
        panic!("vetoed");
    };
    assert!(!trade.state().counterfactual);
}

#[test]
fn a_utility_below_the_threshold_is_vetoed_by_the_net_utility_rule() {
    let veto = RuleOutcome::Veto {
        reason: VetoReason::UtilityBelowThreshold,
    };
    assert_eq!(
        blocked_by(offer(&mut session(), &Utility(Some((1.4, 1.0))), 1_000)),
        (RuleId::NetUtility, veto)
    );
}

#[test]
fn an_uncalibrated_source_blocks_for_missing_path_authority() {
    let missing = RuleOutcome::NotEvaluated {
        reason: MissingReason::MissingPathAuthority,
    };
    assert_eq!(
        blocked_by(offer(&mut session(), &Utility(None), 1_000)),
        (RuleId::NetUtility, missing)
    );
}

#[test]
fn utility_measurement_simulates_the_vetoed_trade_without_moving_limits() {
    let mut session = session();
    session.measure_utility = true;
    let Opening::Opened(mut trade) = offer(&mut session, &Utility(Some((-3.0, 1.0))), 1_000) else {
        panic!("not simulated");
    };
    let veto = RuleOutcome::Veto {
        reason: VetoReason::UtilityBelowThreshold,
    };
    assert_eq!(trade.blocked_by(), Some((RuleId::NetUtility, veto)));
    let stop = trade.figures().stop.exit_price;
    let tick = Tick {
        now_us: T0 + 1_000_000,
        mark: Some(stop),
        observable: true,
        passive_touch: None,
        spread_bps: Some(0.2),
        exit_impact: IMPACT,
    };
    let report = trade.step(&mut session, &tick).unwrap();
    assert!(report.counterfactual);
    assert_eq!(report.exit, ExitReason::VenueStop);
    assert_eq!(
        report.blocked_by.map(|(rule, _)| rule),
        Some(RuleId::NetUtility),
        "the veto stays on record"
    );
    assert_eq!(session.ledger.snapshot(session.now_us).day_stops, 0);
}

#[test]
fn utility_measurement_never_overrides_a_data_veto() {
    let mut session = session();
    session.measure_utility = true;
    let (rule, _) = blocked_by(offer(&mut session, &Utility(Some((-3.0, 1.0))), 3_000_001));
    assert_eq!(rule, RuleId::StaleData);
}

#[test]
fn without_a_source_the_rule_stays_exempt_as_in_the_probe_shadow() {
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(1_000),
        book_valid: true,
        impact: &Fixed,
    };
    let opening = OpenTrade::open(&mut session(), "probe", Fault::None, &view).unwrap();
    assert!(matches!(opening, Opening::Opened(_)));
}
