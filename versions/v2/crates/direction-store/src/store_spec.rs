//! What is written is what is read.
use rusqlite::Connection;
use v2_direction_host::{LiveRow, LogRecord, PieceRow, PressureRow, ZoneRow};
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
            held: 3,
            broken: 1,
            absorbed_quote: 125_000.5,
            depth_ratio: 1.75,
            refill_share: Some(0.8),
        }),
        floor: None,
        live: LiveRow {
            long_share: 0.7,
            short_share: 0.3,
            conflict: 0.6,
            context_for: 1.0 / 3.0,
            context_against: 0.0,
            thesis_net: side.map(|_| 0.25),
            context_nets: [Some(0.4), None, Some(-0.1)],
            risk_net: None,
            timing_net: Some(0.8),
            move_state: "deteriorates".into(),
            move_with: 0.1,
            move_against: 0.3,
            basis_bps: Some(-1.5),
            liquidation_imbalance: None,
            volume_ratio: side.map(|_| 1.2),
            approach_bps: Some(-3.5),
            approach_change_bps: side.map(|_| 0.25),
        },
        pieces: vec![
            piece("cvd@thesis", -0.7, ""),
            piece("cvd@thesis", 0.0, "WarmingUp"),
        ],
        pressure: side.map(|_| PressureRow {
            low_price: 100.0,
            high_price: 100.05,
            from: -1,
            elapsed_us: 4_000_000,
            pushed_quote: 60_000.0,
            push_rate: 15_000.0,
            depth_quote: Some(80_000.0),
            refill_ratio: None,
        }),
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

#[test]
fn the_scoreboard_runs_over_the_persisted_log() {
    use v2_operation_settings::OperationCandidate;
    let settings = OperationCandidate::parse("").unwrap().accept(1).unwrap();
    let [short_us, ..] = settings.direction.scoreboard.horizons_us();
    let mut log = log();
    // A price that rises one basis point per record, and a call that is
    // always up: every scored decision is a hit.
    let step_us = short_us / 10;
    for index in 0..40_u32 {
        let price = 100.0 * 1.000_1_f64.powi(index.cast_signed());
        let at_us = 1_000_000 + u64::from(index) * step_us;
        log.append(&record(at_us, Some(price), Some(Direction::Up)))
            .unwrap();
    }
    log.append(&record(1_000_000 + 40 * step_us, None, None))
        .unwrap();
    let card = log.scoreboard(&settings).unwrap();
    let short = card.piece()[0];
    // Forty decisions, the last ten without a price one horizon later.
    assert_eq!(short.samples(), 30);
    assert_eq!(short.hit_rate(), Some(1.0));
    assert!((short.mean_signed_bps().unwrap() - 10.0).abs() < 0.01);
    assert_eq!(card.settings_fingerprint(), settings.fingerprint());
    // The tables read the same log: the records hold a long share of 0.7.
    let tables = log.tables(&settings).unwrap();
    let band = tables.by_share[2].piece()[0];
    assert_eq!((band.samples(), band.hit_rate()), (30, Some(1.0)));
    assert_eq!(tables.by_share[0].piece()[0].samples(), 0);
    assert!(tables.by_move_state.contains_key("deteriorates"));
}

const T0: u64 = 1_796_774_400_000_000;

#[test]
fn a_run_in_progress_is_read_beside_its_writer_without_writing_anything() {
    let name = format!("direction-read-only-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    // A file that is not there is refused and not created.
    assert!(SqliteDirectionLog::read_only(&path).is_err());
    assert!(!path.exists());
    let mut writer = SqliteDirectionLog::open(&path).unwrap();
    // More records than one step of the reader takes.
    for index in 0..2_500_u64 {
        let written = record(T0 + index, Some(100.0), Some(Direction::Up));
        writer.append(&written).unwrap();
    }
    let reader = SqliteDirectionLog::read_only(&path).unwrap();
    let read = reader.records().unwrap();
    assert_eq!(read.len(), 2_500);
    assert_eq!(read[2_499].instant_us, T0 + 2_499);
    // The writer goes on while the reader is open, and the reader sees it.
    let later = record(T0 + 9_000, Some(101.0), Some(Direction::Down));
    writer.append(&later).unwrap();
    assert_eq!(reader.records().unwrap().len(), 2_501);
    // The reader can write nothing.
    let mut reader = reader;
    assert!(reader.append(&later).is_err());
    drop((reader, writer));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn bounded_run_prunes_by_time_and_limits_the_report_window() {
    let mut store = log();
    let keys = v2_operation_settings::OperationCandidate::parse(
        "retention.window_us = 60000000\nretention.report_rows = 32",
    )
    .unwrap()
    .accept(1)
    .unwrap();
    store.bound(&keys).unwrap();
    for sec in 0..100 {
        store
            .append_scoped(&record(sec * 1_000_000, Some(100.), None), Some("scope"))
            .unwrap();
    }
    let (start, end, rows) = store
        .report_rows("scope", u64::MAX - 7, 95_000_000, 32)
        .unwrap();
    assert_eq!(rows.len(), 32);
    assert_eq!((start, end), (65, 96));
    assert_eq!(
        store.records().unwrap().first().unwrap().instant_us,
        39_000_000
    );
    assert!(
        store
            .report_rows("other", u64::MAX - 7, 95_000_000, 32)
            .is_err()
    );
}
