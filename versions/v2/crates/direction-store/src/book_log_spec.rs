//! Snapshots round-trip through their text and the table.
use rusqlite::Connection;

use super::{BookRow, SqliteBookLog, decode, encode, spawn_book_log};

fn row(at_us: u64) -> BookRow {
    BookRow {
        at_us,
        mid: 47_990.05,
        bids: vec![(47_990.0, 1.25), (47_989.9, 0.004)],
        asks: vec![(47_990.1, 12.5)],
    }
}

#[test]
fn levels_round_trip_through_their_text() {
    let levels = vec![(47_990.0, 1.25), (47_989.9, 0.004)];
    assert_eq!(encode(&levels), "47990:1.25,47989.9:0.004");
    assert_eq!(decode(&encode(&levels)), Some(levels));
    assert_eq!(decode(""), Some(Vec::new()));
    assert_eq!(decode("47990"), None);
    assert_eq!(decode("47990:x"), None);
}

#[test]
fn the_table_keeps_rows_in_time_order() {
    let log = SqliteBookLog::new(Connection::open_in_memory().unwrap()).unwrap();
    log.append(&row(2_000)).unwrap();
    log.append(&row(1_000)).unwrap();
    let rows = log.since(0).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.at_us).collect::<Vec<_>>(),
        vec![1_000, 2_000]
    );
    assert_eq!(rows[0], row(1_000));
    assert_eq!(log.since(1_500).unwrap().len(), 1);
}

#[test]
fn the_writer_keeps_what_was_sent_and_ends_with_its_sender() {
    let folder = std::env::temp_dir().join(format!("book-log-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("book.sqlite");
    let _ = std::fs::remove_file(&path);
    let (sender, writer) = spawn_book_log(&path, 4).unwrap();
    sender.try_send(row(1)).unwrap();
    sender.try_send(row(2)).unwrap();
    drop(sender);
    assert_eq!(writer.join().unwrap(), 2);
    let log = SqliteBookLog::new(Connection::open(&path).unwrap()).unwrap();
    assert_eq!(log.since(0).unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&folder);
}
