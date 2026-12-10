#![cfg(test)]
use crate::{EntryView, ExitReason, Fault, OpenTrade, Opening, Session, Tick, reference_terms};
use v2_execution_economics::Reconciliation;
use v2_risk_contracts::{
    ActionReason, DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, MissingReason,
    PlanBuildError, RuleId, RuleOutcome, TradeSide, VetoReason,
};

const T0: u64 = 20_796 * 86_400_000_000;
const S: u64 = 1_000_000;

struct Fixed(DepthImpact);
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        self.0
    }
}
const IMPACT: DepthImpact = DepthImpact::Available { quote: 0.03 };

fn open(
    session: &mut Session,
    fault: Fault,
    impact: DepthImpact,
) -> Result<Box<OpenTrade>, PlanBuildError> {
    let source = Fixed(impact);
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(1_000),
        book_valid: true,
        impact: &source,
    };
    match OpenTrade::open(session, "live", fault, &view)? {
        Opening::Opened(trade) => Ok(trade),
        Opening::NotOpened(_) => panic!("vetoed"),
    }
}
fn taker_session() -> Session {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    Session::new(terms, T0)
}
fn tick(offset: u64, mark: Option<f64>, touch: Option<f64>) -> Tick {
    Tick {
        now_us: T0 + offset,
        mark,
        observable: mark.is_some(),
        passive_touch: touch,
        spread_bps: mark.map(|_| 0.2),
        exit_impact: if mark.is_some() {
            IMPACT
        } else {
            DepthImpact::Unavailable
        },
    }
}

#[test]
fn taker_entry_books_half_spread_and_impact_once_and_reconciles_with_the_plan() {
    let mut session = taker_session();
    let mut trade = open(&mut session, Fault::None, IMPACT).unwrap();
    let quantity = trade.figures().quantity;
    assert_eq!(
        trade.step(&mut session, &tick(S, Some(100_000.0), None)),
        None
    );
    let stop = trade.figures().stop.exit_price;
    let report = trade
        .step(&mut session, &tick(2 * S, Some(stop), None))
        .unwrap();
    assert_eq!(report.exit, ExitReason::VenueStop);
    let notional = quantity * 100_000.0;
    let entry_slippage = 0.03 + 0.000_01 * notional;
    let exit_cost = quantity * stop * (0.0005 + 0.000_01) + 0.03;
    let expected_cost = 0.0005 * notional + entry_slippage + exit_cost;
    assert!(
        (report.cost_quote - expected_cost).abs() < 1e-9,
        "{} vs {expected_cost}",
        report.cost_quote
    );
    assert_eq!(report.cost_reconciliation, Reconciliation::WithinTolerance);
    assert!(report.loss_beyond_plan_quote < 1e-9);
}

#[test]
fn maker_target_needs_the_opposite_quote_to_cross_it_not_the_midpoint() {
    let mut session = taker_session();
    let mut trade = open(&mut session, Fault::None, IMPACT).unwrap();
    let target = trade.figures().target.exit_price;
    // Mid is above the target but the best bid has not reached it yet.
    assert_eq!(
        trade.step(
            &mut session,
            &tick(S, Some(target + 1.0), Some(target - 0.1))
        ),
        None
    );
    let report = trade
        .step(&mut session, &tick(2 * S, Some(target + 2.0), Some(target)))
        .unwrap();
    assert_eq!(report.exit, ExitReason::Target);
    assert_eq!(
        report.exit_price, target,
        "a resting limit fills at its own price"
    );
}

#[test]
fn entry_without_depth_or_spread_builds_no_plan_and_opens_nothing() {
    let mut session = taker_session();
    assert!(open(&mut session, Fault::None, DepthImpact::Unavailable).is_err());
    let source = Fixed(IMPACT);
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: None,
        book_age_us: Some(0),
        book_valid: true,
        impact: &source,
    };
    assert!(OpenTrade::open(&mut session, "live", Fault::None, &view).is_err());
}

#[test]
fn stale_or_invalid_book_vetoes_the_entry() {
    for (age, valid) in [(Some(3_000_001), true), (Some(0), false), (None, true)] {
        let mut session = taker_session();
        let source = Fixed(IMPACT);
        let view = EntryView {
            side: TradeSide::Short,
            midpoint: 100_000.0,
            spread_bps: Some(0.2),
            book_age_us: age,
            book_valid: valid,
            impact: &source,
        };
        let opening = OpenTrade::open(&mut session, "live", Fault::None, &view).unwrap();
        assert!(matches!(opening, Opening::NotOpened(r) if r.exit == ExitReason::NotOpened));
    }
}

#[test]
fn vetoed_entry_names_the_rule_that_blocked_it() {
    let blocked = |age, valid| {
        let mut session = taker_session();
        let source = Fixed(IMPACT);
        let view = EntryView {
            side: TradeSide::Long,
            midpoint: 100_000.0,
            spread_bps: Some(0.2),
            book_age_us: age,
            book_valid: valid,
            impact: &source,
        };
        match OpenTrade::open(&mut session, "live", Fault::None, &view).unwrap() {
            Opening::NotOpened(report) => report.blocked_by,
            Opening::Opened(_) => panic!("opened"),
        }
    };
    let stale = RuleOutcome::Veto {
        reason: VetoReason::DataStale,
    };
    assert_eq!(
        blocked(Some(3_000_001), true),
        Some((RuleId::StaleData, stale))
    );
    let invalid = RuleOutcome::Veto {
        reason: VetoReason::BookInvalid,
    };
    assert_eq!(
        blocked(Some(0), false),
        Some((RuleId::BookValidity, invalid))
    );
    let unknown = RuleOutcome::NotEvaluated {
        reason: MissingReason::BookAgeUnknown,
    };
    assert_eq!(blocked(None, true), Some((RuleId::StaleData, unknown)));
}

#[test]
fn closed_trade_reports_each_cost_component_and_they_add_up() {
    let mut session = taker_session();
    let mut trade = open(&mut session, Fault::None, IMPACT).unwrap();
    let quantity = trade.figures().quantity;
    let stop = trade.figures().stop.exit_price;
    let r = trade
        .step(&mut session, &tick(S, Some(stop), None))
        .unwrap();
    assert_eq!(r.blocked_by, None);
    assert_eq!(
        (r.entry_liquidity, r.exit_liquidity),
        (LegLiquidity::Taker, LegLiquidity::Taker)
    );
    let notional = quantity * 100_000.0;
    assert!((r.entry_notional_quote - notional).abs() < 1e-9);
    assert!((r.entry_fee_quote - 0.0005 * notional).abs() < 1e-9);
    assert!((r.exit_fee_quote - 0.0005 * quantity * stop).abs() < 1e-9);
    assert!((r.half_spread_quote - 0.000_01 * (notional + quantity * stop)).abs() < 1e-9);
    assert!(
        (r.impact_quote - 0.06).abs() < 1e-9,
        "entry and exit impact"
    );
    let parts = r.entry_fee_quote + r.exit_fee_quote + r.half_spread_quote + r.impact_quote;
    assert!((parts - r.cost_quote).abs() < 1e-9);
    assert_eq!(
        (r.margin_used_quote, r.fees.maker_bps, r.fees.taker_bps),
        (trade.figures().margin_used_quote, 2.0, 5.0)
    );
}

#[test]
fn commanded_exit_while_price_is_unknown_fills_at_the_first_known_price() {
    let mut session = taker_session();
    let mut trade = open(&mut session, Fault::Reject, IMPACT).unwrap();
    // Protection is rejected while the local book is down: tier 0 orders the
    // exit, but there is no price to book the fill at.
    assert_eq!(trade.step(&mut session, &tick(S, None, None)), None);
    assert_eq!(trade.step(&mut session, &tick(2 * S, None, None)), None);
    let report = trade
        .step(&mut session, &tick(3 * S, Some(99_990.0), None))
        .unwrap();
    assert_eq!(
        report.exit,
        ExitReason::Tier0(ActionReason::ProtectionNotConfirmed)
    );
    assert_eq!((report.exit_price, report.holding_us), (99_990.0, 3 * S));
    assert_eq!(report.held_blind_us, 2 * S);
}

#[test]
fn exit_whose_cost_is_unknown_is_never_booked_as_free() {
    let mut session = taker_session();
    let mut trade = open(&mut session, Fault::None, IMPACT).unwrap();
    let stop = trade.figures().stop.exit_price;
    let mut blind_depth = tick(S, Some(stop), None);
    blind_depth.exit_impact = DepthImpact::Unavailable;
    assert_eq!(
        trade.step(&mut session, &blind_depth),
        None,
        "no fill without a cost"
    );
    let report = trade
        .step(&mut session, &tick(2 * S, Some(stop - 5.0), None))
        .unwrap();
    assert_eq!(report.exit, ExitReason::VenueStop);
    assert!(report.cost_quote > 0.0);
}

fn stop_out(session: &mut Session) -> crate::TradeReport {
    let mut trade = open(session, Fault::None, IMPACT).unwrap();
    let now = session.now_us;
    let stop = trade.figures().stop.exit_price;
    let mut t = tick(0, Some(stop), None);
    t.now_us = now + S;
    trade.step(session, &t).unwrap()
}

#[test]
fn measurement_mode_opens_a_breaker_vetoed_entry_as_counterfactual() {
    let mut session = taker_session();
    session.measure_breakers = true;
    for _ in 0..3 {
        assert!(!stop_out(&mut session).counterfactual);
    }
    let fourth = stop_out(&mut session);
    assert!(fourth.counterfactual);
    let veto = RuleOutcome::Veto {
        reason: VetoReason::DailyStopCount,
    };
    assert_eq!(
        fourth.blocked_by,
        Some((RuleId::DailyBreaker, veto)),
        "the veto stays on record"
    );
    assert_eq!(fourth.exit, ExitReason::VenueStop);
    let ledger = session.ledger.snapshot(session.now_us);
    assert_eq!(
        ledger.day_stops, 3,
        "a trade Risk would have blocked never moves the real limits"
    );
}

#[test]
fn measurement_mode_never_overrides_a_safety_veto() {
    let mut session = taker_session();
    session.measure_breakers = true;
    for _ in 0..3 {
        stop_out(&mut session);
    }
    let source = Fixed(IMPACT);
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(3_000_001),
        book_valid: true,
        impact: &source,
    };
    let opening = OpenTrade::open(&mut session, "live", Fault::None, &view).unwrap();
    let Opening::NotOpened(report) = opening else {
        panic!("opened on stale data")
    };
    let stale = RuleOutcome::Veto {
        reason: VetoReason::DataStale,
    };
    assert_eq!(report.blocked_by, Some((RuleId::StaleData, stale)));
}

#[test]
fn without_measurement_mode_the_breaker_veto_is_enforced() {
    let mut session = taker_session();
    for _ in 0..3 {
        stop_out(&mut session);
    }
    let source = Fixed(IMPACT);
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &source,
    };
    assert!(matches!(
        OpenTrade::open(&mut session, "live", Fault::None, &view).unwrap(),
        Opening::NotOpened(_)
    ));
}
