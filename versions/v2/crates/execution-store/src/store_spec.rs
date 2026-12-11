//! The open simulated position survives a stop of the process.
use rusqlite::Connection;
use v2_execution_port::PositionStore;
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{Fault, OpenState};

use crate::{RecordError, SqlitePositionStore, StoreError};

fn store() -> SqlitePositionStore {
    SqlitePositionStore::new(Connection::open_in_memory().unwrap()).unwrap()
}

fn position() -> OpenState {
    OpenState {
        side: TradeSide::Short,
        quantity: 0.012_345_678_9,
        midpoint: 100_000.1,
        spread_bps: 0.2,
        target_distance_bps: 35.0,
        stop_distance_bps: 1.0 / 3.0,
        opened_at_us: 1_796_774_400_000_000,
        last_seen_us: u64::MAX,
        buy_impact_quote: 0.03,
        sell_impact_quote: 0.04,
        protection_confirmed: true,
        counterfactual: false,
        fault: Fault::LateAck { delay_us: 250_000 },
        entry_half_spread_quote: 0.012,
        entry_impact_quote: 0.03,
        max_favorable_bps: 12.5,
        max_adverse_bps: -3.25,
        held_blind_us: 7,
        unprotected_us: 11,
    }
}

#[test]
fn a_saved_position_is_read_back_identical() {
    let mut store = store();
    assert_eq!(store.load(), Ok(None));
    for fault in [
        Fault::None,
        Fault::Reject,
        Fault::Silence,
        Fault::LateAck { delay_us: 250_000 },
    ] {
        let saved = OpenState {
            fault,
            side: TradeSide::Long,
            ..position()
        };
        assert_eq!(store.save(&saved), Ok(()));
        assert_eq!(store.load(), Ok(Some(saved)));
    }
    assert_eq!(store.save(&position()), Ok(()));
    assert_eq!(store.load(), Ok(Some(position())));
}

#[test]
fn a_closed_position_is_cleared_from_the_slot() {
    let mut store = store();
    store.save(&position()).unwrap();
    assert_eq!(store.clear(), Ok(()));
    assert_eq!(store.load(), Ok(None));
}
