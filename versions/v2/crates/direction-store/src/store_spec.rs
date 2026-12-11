//! What is written is what is read.
use rusqlite::Connection;
use v2_direction_host::{LogRecord, PieceRow, ZoneRow};
use v2_entry_signals::Direction;

use crate::{LogSink, RecordError, SqliteDirectionLog, StoreError};

pub(crate) fn record(instant_us: u64, price: Option<f64>, side: Option<Direction>) -> LogRecord {
    let piece = |piece: &str, signed_strength: f64, abstention: &str| PieceRow {
        piece: piece.into(),
        role: "Thesis".into(),
        family: "OrderFlow".into(),
        signed_strength,
        abstention: abstention.into(),
    };
    LogRecord {
        instant_us,
        settings_fingerprint: u64::MAX - 7,
        reference_price: price,
        side,
        strength: side.map(|_| 0.1 + 0.2),
        reason: if side.is_some() {
            String::new()
        } else {
            "WarmingUp(Thesis)".into()
        },
        ceiling: side.map(|_| ZoneRow {
            distance_bps: 12.3,
            strength: 1.0 / 3.0,
        }),
        floor: None,
        pieces: vec![
            piece("cvd@thesis", -0.7, ""),
            piece("hurst", 0.0, "WarmingUp"),
        ],
        skipped: if side.is_some() {
            vec![]
        } else {
            vec!["trend".into(), "ofi".into()]
        },
    }
}

fn log() -> SqliteDirectionLog {
    SqliteDirectionLog::new(Connection::open_in_memory().unwrap()).unwrap()
}

#[test]
fn reading_back_gives_identical_records_in_the_order_written() {
    let written = [
        record(1_000, Some(100.25), Some(Direction::Up)),
        record(2_000, None, None),
        record(3_000, Some(f64::MIN_POSITIVE), Some(Direction::Down)),
    ];
    let mut log = log();
    for record in &written {
        log.append(record).unwrap();
    }
    assert_eq!(log.records().unwrap(), written);
    // The decision log holds the records that have a reference price.
    let decisions = log.decisions().unwrap();
    let lines: Vec<_> = decisions
        .iter()
        .map(|line| (line.at_us, line.side))
        .collect();
    assert_eq!(
        lines,
        [(1_000, Some(Direction::Up)), (3_000, Some(Direction::Down))]
    );
    assert_eq!(decisions[0].reference_price, 100.25);
}

#[test]
fn a_row_that_is_corrupt_or_foreign_is_refused_with_its_reason() {
    let mut log = log();
    log.append(&record(1_000, Some(100.0), None)).unwrap();
    let change = |sql: &str| log.connection.execute(sql, []).unwrap();
    change("UPDATE direction_measurement SET record = replace(record, 'cvd', 'cvx')");
    assert_eq!(
        log.records(),
        Err(StoreError::Record(RecordError::Checksum))
    );
    change("UPDATE direction_measurement SET record = 'something else'");
    assert_eq!(log.records(), Err(StoreError::Record(RecordError::Foreign)));
}
