//! The book snapshot feed: at each decision instant the best
//! [`LEVELS`] levels of each side go to the book log, off the decision
//! path. MEASUREMENT ONLY.
//!
//! With `V2_BOOK_LOG_PATH` naming a SQLite file a writer thread of its own
//! keeps them (`v2_direction_store::spawn_book_log`). The owner sends with
//! `try_send` and never waits; a full channel drops the snapshot.
use std::sync::mpsc::SyncSender;

use v2_direction_store::{BookRow, spawn_book_log};
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

/// Levels kept on each side.
pub(crate) const LEVELS: usize = 20;
/// Snapshots the channel holds before it drops.
const CAPACITY: usize = 256;

/// The sender of the log `V2_BOOK_LOG_PATH` names; `None` when unset or
/// when the file cannot be opened (reported on standard error).
pub(crate) fn from_environment() -> Option<SyncSender<BookRow>> {
    let path = std::env::var_os("V2_BOOK_LOG_PATH")?;
    match spawn_book_log(std::path::Path::new(&path), CAPACITY) {
        Ok((sender, _writer)) => Some(sender),
        Err(error) => {
            eprintln!("book log unavailable: {error}");
            None
        }
    }
}

/// The snapshot of `market` at `at_us`; `None` without both sides.
pub(crate) fn row(market: &MarketStateSnapshot, at_us: u64) -> Option<BookRow> {
    let (bid, ask) = (market.bids.first()?, market.asks.first()?);
    let take = |side: &[BookLevel]| {
        side.iter()
            .take(LEVELS)
            .map(|level| (level.price, level.quantity))
            .collect()
    };
    Some(BookRow {
        at_us,
        mid: (bid.price + ask.price) / 2.0,
        bids: take(&market.bids),
        asks: take(&market.asks),
    })
}

/// Sends the snapshot of `market`, dropping it when the channel is full.
pub(crate) fn send(sender: &SyncSender<BookRow>, market: &MarketStateSnapshot, at_us: u64) {
    if let Some(row) = row(market, at_us) {
        let _ = sender.try_send(row);
    }
}

#[cfg(test)]
#[path = "book_snapshot_spec.rs"]
mod spec;
