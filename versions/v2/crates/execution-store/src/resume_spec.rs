//! The shadow port, stopped with a position open, resumes it from SQLite.
use rusqlite::Connection;
use v2_execution_port::{ExecutionPort, OpenOutcome, ShadowExecution};
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, TradeSide};
use v2_risk_simulation::{EntryView, Session, reference_terms};

use crate::SqlitePositionStore;

const T0: u64 = 20_796 * 86_400_000_000;

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.03 }
    }
}

fn session() -> Session {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    Session::new(terms, T0)
}

#[test]
fn a_position_open_at_shutdown_is_resumed_on_the_next_start() {
    let view = EntryView {
        side: TradeSide::Short,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &Fixed,
    };
    let mut port = ShadowExecution::new(session());
    assert_eq!(port.open("probe", &view), Ok(OpenOutcome::Opened));
    let mut store = SqlitePositionStore::new(Connection::open_in_memory().unwrap()).unwrap();
    assert_eq!(port.shut_down(&mut store), Ok(()));
    drop(port);

    let kept = store.load().unwrap().expect("the position was stored");
    let resumed = ShadowExecution::resume(session(), "probe", &kept).unwrap();
    assert!(resumed.has_open_position());
}
