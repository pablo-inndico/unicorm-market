#![cfg(test)]
//! One port, two modes: `shadow` simulates locally through the existing
//! simulation, `real` refuses everything.
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, TradeSide};
use v2_risk_simulation::{
    EntryView, ExitReason, Fault, OpenState, OpenTrade, Opening, Session, Tick, reference_terms,
};

use crate::{
    ExecutionError, ExecutionPort, OpenOutcome, PositionStore, RealExecution, ShadowExecution,
};

const T0: u64 = 20_796 * 86_400_000_000;
const SECOND_US: u64 = 1_000_000;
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

fn view() -> EntryView<'static> {
    EntryView {
        side: TradeSide::Short,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &Fixed,
    }
}

fn tick(seconds: u64, mark: f64) -> Tick {
    Tick {
        now_us: T0 + seconds * SECOND_US,
        mark: Some(mark),
        observable: true,
        passive_touch: None,
        spread_bps: Some(0.2),
        exit_impact: IMPACT,
    }
}

/// Keeps what it is given, or refuses to.
#[derive(Default)]
struct Memory {
    saved: Vec<OpenState>,
    broken: bool,
}
impl PositionStore for Memory {
    fn save(&mut self, state: &OpenState) -> Result<(), &'static str> {
        if self.broken {
            return Err("disk full");
        }
        self.saved.push(*state);
        Ok(())
    }
}

fn opened() -> ShadowExecution {
    let mut port = ShadowExecution::new(session());
    assert_eq!(port.open("probe", &view()), Ok(OpenOutcome::Opened));
    port
}

#[test]
fn shadow_opens_and_closes_with_the_costs_of_the_existing_simulation() {
    let mut port = opened();
    assert!(port.has_open_position());
    // The same trade, run directly on the simulation.
    let mut direct_session = session();
    let Ok(Opening::Opened(mut direct)) =
        OpenTrade::open(&mut direct_session, "probe", Fault::None, &view())
    else {
        panic!("vetoed");
    };
    let mut closed = None;
    for second in 1..=120 {
        let mark = 100_000.0 - 15.0 * second as f64;
        let expected = direct.step(&mut direct_session, &tick(second, mark));
        let report = port.observe(&tick(second, mark)).unwrap();
        assert_eq!(report, expected);
        if report.is_some() {
            closed = report;
            break;
        }
    }
    let report = closed.expect("the falling price reaches the target of a short");
    assert_eq!(report.exit, ExitReason::Target);
    assert!(report.cost_quote > 0.0 && report.net_quote < report.gross_quote);
    assert!(!port.has_open_position());
}

#[test]
fn shadow_holds_one_position_at_a_time() {
    let mut port = opened();
    assert_eq!(
        port.open("second", &view()),
        Err(ExecutionError::PositionAlreadyOpen)
    );
    let mut idle = ShadowExecution::new(session());
    assert_eq!(idle.observe(&tick(1, 100_000.0)), Ok(None));
}

#[test]
fn shutting_down_persists_the_open_position_so_it_is_never_lost() {
    let mut port = opened();
    assert_eq!(port.observe(&tick(1, 100_010.0)), Ok(None));
    let mut store = Memory::default();
    assert_eq!(port.shut_down(&mut store), Ok(()));
    assert_eq!(store.saved.len(), 1);
    assert_eq!(store.saved[0].side, TradeSide::Short);
    assert_eq!(store.saved[0].last_seen_us, T0 + SECOND_US);

    let mut resumed = ShadowExecution::resume(session(), "probe", &store.saved[0]).unwrap();
    assert!(resumed.has_open_position());
    assert_eq!(resumed.observe(&tick(2, 100_010.0)), Ok(None));
}

#[test]
fn a_store_that_fails_keeps_the_position_in_the_port_and_says_so() {
    let mut port = opened();
    let mut store = Memory {
        broken: true,
        ..Memory::default()
    };
    assert_eq!(
        port.shut_down(&mut store),
        Err(ExecutionError::NotPersisted("disk full"))
    );
    assert!(port.has_open_position());
    store.broken = false;
    assert_eq!(port.shut_down(&mut store), Ok(()));
    assert_eq!(store.saved.len(), 1);
}

#[test]
fn shutting_down_without_a_position_saves_nothing() {
    let mut port = ShadowExecution::new(session());
    let mut store = Memory::default();
    assert_eq!(port.shut_down(&mut store), Ok(()));
    assert!(store.saved.is_empty());
}

#[test]
fn real_execution_refuses_every_call_and_touches_nothing() {
    let mut port = RealExecution;
    let disabled = ExecutionError::RealExecutionDisabled;
    assert_eq!(port.open("probe", &view()), Err(disabled));
    assert_eq!(port.observe(&tick(1, 100_000.0)), Err(disabled));
    let mut store = Memory::default();
    assert_eq!(port.shut_down(&mut store), Err(disabled));
    assert!(store.saved.is_empty());
    assert!(!port.has_open_position());
}
