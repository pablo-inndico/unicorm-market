//! The book snapshot log: the best levels of each side of the order book,
//! kept beside the direction records so a run can be read back as a
//! heatmap of resting liquidity. MEASUREMENT ONLY: nothing reads it on the
//! decision path.
//!
//! One row per decision instant: `at_us` (exchange time), the midpoint and
//! the levels of each side, best first, as `price:quantity` pairs joined by
//! commas. A writer thread of its own keeps them; the publisher sends with
//! `try_send` and never waits.
use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{Builder, JoinHandle};

use rusqlite::{Connection, params};

/// One snapshot of the book.
#[derive(Clone, Debug, PartialEq)]
pub struct BookRow {
    /// Exchange time of the decision instant, in microseconds.
    pub at_us: u64,
    /// Midpoint of the best bid and ask.
    pub mid: f64,
    /// Bid levels, best first: `(price, base quantity)`.
    pub bids: Vec<(f64, f64)>,
    /// Ask levels, best first: `(price, base quantity)`.
    pub asks: Vec<(f64, f64)>,
}

/// `levels` as `price:quantity` pairs joined by commas.
#[must_use]
pub fn encode(levels: &[(f64, f64)]) -> String {
    levels
        .iter()
        .map(|(price, quantity)| format!("{price}:{quantity}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The levels `text` holds; `None` when any pair does not parse.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<(f64, f64)>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(',')
        .map(|pair| {
            let (price, quantity) = pair.split_once(':')?;
            Some((price.parse().ok()?, quantity.parse().ok()?))
        })
        .collect()
}

/// The SQLite table of snapshots.
pub struct SqliteBookLog {
    connection: Connection,
}

impl SqliteBookLog {
    /// A log over `connection`, creating its table when missing.
    ///
    /// # Errors
    /// When SQLite refuses the table.
    pub fn new(connection: Connection) -> rusqlite::Result<Self> {
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS book_snapshot (
                 at_us INTEGER NOT NULL,
                 mid REAL NOT NULL,
                 bids TEXT NOT NULL,
                 asks TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS book_snapshot_at ON book_snapshot (at_us);",
        )?;
        Ok(Self { connection })
    }

    /// Keeps `row`.
    ///
    /// # Errors
    /// When SQLite refuses it.
    pub fn append(&self, row: &BookRow) -> rusqlite::Result<()> {
        let at_us = i64::try_from(row.at_us).unwrap_or(i64::MAX);
        self.connection.execute(
            "INSERT INTO book_snapshot (at_us, mid, bids, asks) VALUES (?1, ?2, ?3, ?4)",
            params![at_us, row.mid, encode(&row.bids), encode(&row.asks)],
        )?;
        Ok(())
    }

    /// Every row from `from_us` on, oldest first.
    ///
    /// # Errors
    /// When SQLite refuses the read.
    pub fn since(&self, from_us: u64) -> rusqlite::Result<Vec<BookRow>> {
        let from = i64::try_from(from_us).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare(
            "SELECT at_us, mid, bids, asks FROM book_snapshot WHERE at_us >= ?1 ORDER BY at_us",
        )?;
        let rows = statement.query_map([from], |row| {
            let at_us: i64 = row.get(0)?;
            let (bids, asks): (String, String) = (row.get(2)?, row.get(3)?);
            Ok(BookRow {
                at_us: u64::try_from(at_us).unwrap_or(0),
                mid: row.get(1)?,
                bids: decode(&bids).unwrap_or_default(),
                asks: decode(&asks).unwrap_or_default(),
            })
        })?;
        rows.collect()
    }
}

/// Opens `path` and starts a writer over a channel of `capacity` rows.
///
/// # Errors
/// When the file cannot be opened or the thread cannot be started.
pub fn spawn_book_log(
    path: &Path,
    capacity: usize,
) -> io::Result<(SyncSender<BookRow>, JoinHandle<u64>)> {
    let log = Connection::open(path)
        .and_then(SqliteBookLog::new)
        .map_err(io::Error::other)?;
    let (sender, rows) = sync_channel(capacity.max(1));
    let thread = Builder::new()
        .name("book-log-writer".into())
        .spawn(move || write_all(&log, &rows))?;
    Ok((sender, thread))
}

fn write_all(log: &SqliteBookLog, rows: &Receiver<BookRow>) -> u64 {
    rows.iter().filter(|row| log.append(row).is_ok()).count() as u64
}

#[cfg(test)]
#[path = "book_log_spec.rs"]
mod spec;
