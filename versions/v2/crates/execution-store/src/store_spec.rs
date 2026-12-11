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

#[test]
fn a_failed_write_returns_the_error_and_keeps_the_earlier_position() {
    let mut store = store();
    store.save(&position()).unwrap();
    store
        .connection
        .pragma_update(None, "query_only", true)
        .unwrap();
    let later = OpenState {
        last_seen_us: 5,
        ..position()
    };
    assert_eq!(
        store.save(&later),
        Err("the open position could not be written")
    );
    assert_eq!(store.load(), Ok(Some(position())));
    assert!(matches!(store.clear(), Err(StoreError::Database(_))));
    assert_eq!(store.load(), Ok(Some(position())));
}

#[test]
fn an_unknown_impact_comes_back_as_the_same_bits() {
    let mut store = store();
    let unknown = OpenState {
        buy_impact_quote: f64::NAN,
        ..position()
    };
    store.save(&unknown).unwrap();
    let back = store.load().unwrap().unwrap();
    assert_eq!(back.buy_impact_quote.to_bits(), f64::NAN.to_bits());
    assert_eq!(back.sell_impact_quote, unknown.sell_impact_quote);
}

fn stored(store: &SqlitePositionStore) -> String {
    let sql = "SELECT record FROM execution_open_position WHERE slot = 1";
    store
        .connection
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn tampered(text: &str) -> Result<Option<OpenState>, StoreError> {
    let store = store();
    let sql = "INSERT INTO execution_open_position (slot, record) VALUES (1, ?1)";
    store.connection.execute(sql, [text]).unwrap();
    store.load()
}

#[test]
fn a_record_whose_content_changed_is_rejected_by_its_checksum() {
    let mut store = store();
    store.save(&position()).unwrap();
    let good = stored(&store);
    assert_eq!(tampered(&good), Ok(Some(position())));
    // The side changed by hand: still parseable, no longer the record.
    let flipped = good.replacen("short ", "long ", 1);
    assert_eq!(
        tampered(&flipped),
        Err(StoreError::Record(RecordError::Checksum))
    );
    let cut = &good[..good.len() - 20];
    assert!(matches!(tampered(cut), Err(StoreError::Record(_))));
}

/// A record with `body` and a checksum that matches it.
fn sealed(store: &mut SqlitePositionStore, change: impl Fn(&str) -> String) -> String {
    store.save(&position()).unwrap();
    let good = stored(store);
    let (body, _) = good.rsplit_once(" #").unwrap();
    crate::record::seal(&change(body))
}

#[test]
fn a_record_of_another_writer_or_version_is_foreign() {
    let mut store = store();
    let other = sealed(&mut store, |body| {
        body.replacen("execution-open-position/1", "execution-open-position/2", 1)
    });
    assert_eq!(
        tampered(&other),
        Err(StoreError::Record(RecordError::Foreign))
    );
    assert_eq!(
        tampered("hello"),
        Err(StoreError::Record(RecordError::Foreign))
    );
    assert_eq!(tampered(""), Err(StoreError::Record(RecordError::Foreign)));
}

#[test]
fn a_sealed_record_with_an_unknown_word_or_an_extra_field_is_malformed() {
    let mut store = store();
    let malformed = |name| Err(StoreError::Record(RecordError::Malformed(name)));
    let sideways = sealed(&mut store, |body| body.replacen(" short ", " flat ", 1));
    assert_eq!(tampered(&sideways), malformed("side"));
    let odd = sealed(&mut store, |body| body.replacen(" late_ack ", " maybe ", 1));
    assert_eq!(tampered(&odd), malformed("fault"));
    let longer = sealed(&mut store, |body| body.to_owned() + " 0");
    assert_eq!(tampered(&longer), malformed("extra field"));
    let shorter = sealed(&mut store, |body| {
        body.rsplit_once(' ').unwrap().0.to_owned()
    });
    assert_eq!(tampered(&shorter), malformed("real number"));
}
