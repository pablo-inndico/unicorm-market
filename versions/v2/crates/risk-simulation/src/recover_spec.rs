#![cfg(test)]
use crate::{
    EntryView, ExitReason, Fault, OpenState, OpenTrade, Opening, RecoveryError, Session, Tick,
    reference_terms,
};
use v2_risk_contracts::{
    ActionReason, DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, TradeSide,
};

const T0: u64 = 20_796 * 86_400_000_000;
const S: u64 = 1_000_000;
const IMPACT: DepthImpact = DepthImpact::Available { quote: 0.03 };

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        IMPACT
    }
}
fn session() -> Session {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    Session::new(terms, T0)
}
fn opened(session: &mut Session) -> Box<OpenTrade> {
    let view = EntryView {
        side: TradeSide::Short,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &Fixed,
    };
    match OpenTrade::open(session, "live", Fault::None, &view).unwrap() {
        Opening::Opened(trade) => trade,
        Opening::NotOpened(_) => panic!("vetoed"),
    }
}
fn tick(offset: u64, mark: f64) -> Tick {
    Tick {
        now_us: T0 + offset,
        mark: Some(mark),
        observable: true,
        passive_touch: None,
        spread_bps: Some(0.2),
        exit_impact: IMPACT,
    }
}
/// Runs 10 s, snapshots, and returns the state a restart would find.
fn state_after_ten_seconds(session: &mut Session) -> (OpenState, f64, f64) {
    let mut trade = opened(session);
    for second in 1..=10 {
        assert_eq!(trade.step(session, &tick(second * S, 100_020.0)), None);
    }
    let (target, stop) = (
        trade.figures().target.exit_price,
        trade.figures().stop.exit_price,
    );
    (trade.state(), target, stop)
}

#[test]
fn recovered_position_keeps_its_plan_protection_and_measurements() {
    let mut before = session();
    let (state, target, stop) = state_after_ten_seconds(&mut before);
    assert!(state.protection_confirmed);
    assert_eq!(
        (state.last_seen_us, state.side),
        (T0 + 10 * S, TradeSide::Short)
    );
    // New process, 50 s later.
    let mut after = session();
    let mut trade = OpenTrade::recover(&mut after, "live", &state).unwrap();
    assert_eq!(
        (
            trade.figures().target.exit_price,
            trade.figures().stop.exit_price
        ),
        (target, stop)
    );
    assert_eq!(trade.figures().quantity, state.quantity);
    assert_eq!(
        trade.step(&mut after, &tick(60 * S, 100_010.0)),
        None,
        "still protected: hold"
    );
    let report = trade.step(&mut after, &tick(61 * S, stop)).unwrap();
    assert_eq!(report.exit, ExitReason::VenueStop);
    assert_eq!(report.opened_at_us, T0);
    assert_eq!(report.holding_us, 61 * S);
    assert_eq!(
        report.held_blind_us,
        50 * S,
        "downtime is time held without observability"
    );
    assert!(
        report.max_adverse_bps <= -2.0,
        "excursions before the restart are kept"
    );
    let parts = report.entry_fee_quote
        + report.exit_fee_quote
        + report.half_spread_quote
        + report.impact_quote;
    assert!((parts - report.cost_quote).abs() < 1e-9);
    assert!(
        (report.impact_quote - 0.06).abs() < 1e-9,
        "entry impact survived the restart"
    );
}

#[test]
fn recovery_without_confirmed_protection_exits_at_once() {
    let mut before = session();
    let (mut state, _, _) = state_after_ten_seconds(&mut before);
    state.protection_confirmed = false;
    let mut after = session();
    let mut trade = OpenTrade::recover(&mut after, "live", &state).unwrap();
    let report = trade.step(&mut after, &tick(60 * S, 100_010.0)).unwrap();
    assert_eq!(
        report.exit,
        ExitReason::Tier0(ActionReason::ProtectionNotConfirmed)
    );
}

#[test]
fn recovery_that_cannot_reproduce_the_plan_is_refused() {
    let mut before = session();
    let (mut state, _, _) = state_after_ten_seconds(&mut before);
    state.quantity += 0.001;
    let mut after = session();
    assert_eq!(
        OpenTrade::recover(&mut after, "live", &state).err(),
        Some(RecoveryError::PlanMismatch)
    );
    state.quantity -= 0.001;
    state.midpoint = f64::NAN;
    assert!(matches!(
        OpenTrade::recover(&mut after, "live", &state),
        Err(RecoveryError::Plan(_))
    ));
}

#[test]
fn deadline_passed_during_downtime_closes_on_the_first_tick() {
    let mut before = session();
    let (state, _, _) = state_after_ten_seconds(&mut before);
    let mut after = session();
    let mut trade = OpenTrade::recover(&mut after, "live", &state).unwrap();
    let report = trade.step(&mut after, &tick(700 * S, 100_010.0)).unwrap();
    assert_eq!(
        report.exit,
        ExitReason::Tier0(ActionReason::DeadlineReached)
    );
    assert_eq!(report.held_past_deadline_us, 100 * S);
}
