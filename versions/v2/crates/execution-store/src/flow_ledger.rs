//! The closes the limit ledger is replayed from, one sealed row each.
//!
//! A row carries the fingerprint of the settings it was written under,
//! the close time, whether the stop closed it and the net result as its
//! exact bit pattern, followed by a checksum. A row that does not match
//! its checksum, or that other settings wrote, makes the whole ledger
//! untrusted: the reader is told why and nothing is replayed.
use rusqlite::{Connection, params};
use v2_entry_flow::{LEDGER_WINDOW_US, LedgerClose, LedgerRejection, LedgerStart};

use crate::StoreError;
use crate::record::seal;

const FORMAT: &str = "entry-flow-ledger/1";

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

pub(crate) fn create(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute(
            "CREATE TABLE IF NOT EXISTS entry_flow_ledger (
               id INTEGER PRIMARY KEY AUTOINCREMENT, closed_at_us INTEGER NOT NULL,
               record TEXT NOT NULL)",
            [],
        )
        .map(|_| ())
        .map_err(database)
}

fn encode(settings_fingerprint: u64, close: &LedgerClose) -> String {
    let body = format!(
        "{FORMAT} {settings_fingerprint} {} {} {:016x}",
        close.closed_at_us,
        u8::from(close.by_stop),
        close.net_quote.to_bits()
    );
    seal(&body)
}

/// The fingerprint and the close of a row; `None` when it is not a row
/// this store wrote, whole.
fn decode(text: &str) -> Option<(u64, LedgerClose)> {
    let (body, _) = text.rsplit_once(" #")?;
    if seal(body) != text {
        return None;
    }
    let mut words = body.split(' ');
    if words.next()? != FORMAT {
        return None;
    }
    let fingerprint = words.next()?.parse().ok()?;
    let closed_at_us = words.next()?.parse().ok()?;
    let by_stop = match words.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let net_quote = f64::from_bits(u64::from_str_radix(words.next()?, 16).ok()?);
    let close = LedgerClose {
        closed_at_us,
        net_quote,
        by_stop,
    };
    words.next().is_none().then_some((fingerprint, close))
}

pub(crate) fn append(
    connection: &Connection,
    settings_fingerprint: u64,
    close: &LedgerClose,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO entry_flow_ledger (closed_at_us, record) VALUES (?1, ?2)",
            params![
                close.closed_at_us.cast_signed(),
                encode(settings_fingerprint, close)
            ],
        )
        .map(|_| ())
        .map_err(database)
}

/// The ledger as of `now_us` for settings of `settings_fingerprint`:
/// every close of the ledger window, oldest first, or why not.
pub(crate) fn load(
    connection: &Connection,
    settings_fingerprint: u64,
    now_us: u64,
) -> Result<LedgerStart, StoreError> {
    let since = now_us.saturating_sub(LEDGER_WINDOW_US).cast_signed();
    let mut statement = connection
        .prepare("SELECT record FROM entry_flow_ledger WHERE closed_at_us >= ?1 ORDER BY id")
        .map_err(database)?;
    let rows = statement
        .query_map([since], |row| row.get::<_, String>(0))
        .map_err(database)?;
    let mut closes = Vec::new();
    for text in rows {
        let Some((fingerprint, close)) = decode(&text.map_err(database)?) else {
            return Ok(LedgerStart::Rejected(LedgerRejection::Corrupt));
        };
        if fingerprint != settings_fingerprint {
            return Ok(LedgerStart::Rejected(LedgerRejection::ForeignSettings));
        }
        closes.push(close);
    }
    Ok(LedgerStart::Restored(closes))
}
