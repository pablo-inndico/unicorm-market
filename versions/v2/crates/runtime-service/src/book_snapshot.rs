//! The book snapshot feed: at each decision instant the resting quantity
//! of each side, summed into buckets of [`BUCKET_BPS`] of the midpoint and
//! kept for the nearest [`LEVELS`] buckets, goes to the book log, off the
//! decision path. MEASUREMENT ONLY.
//!
//! Bucket `k` (from 0) of a side holds the levels whose distance from the
//! midpoint is in `[k, k + 1) * BUCKET_BPS` bps; its price is the bucket's
//! edge nearest the midpoint. Buckets with no level are left out.
//!
//! With `V2_BOOK_LOG_PATH` naming a SQLite file a writer thread of its own
//! keeps them (`v2_direction_store::spawn_book_log`). The owner sends with
//! `try_send` and never waits; a full channel drops the snapshot.
use std::sync::mpsc::SyncSender;

use v2_direction_store::{BookRow, spawn_book_log};
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

/// Buckets kept on each side.
pub(crate) const LEVELS: usize = 40;
/// Width of a bucket, in bps of the midpoint.
pub(crate) const BUCKET_BPS: f64 = 1.0;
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
    let mid = (bid.price + ask.price) / 2.0;
    Some(BookRow {
        at_us,
        mid,
        bids: buckets(&market.bids, mid, -1.0),
        asks: buckets(&market.asks, mid, 1.0),
    })
}

/// The levels of one side summed into buckets; `sign` is +1 for asks.
fn buckets(side: &[BookLevel], mid: f64, sign: f64) -> Vec<(f64, f64)> {
    let width = mid * BUCKET_BPS / 10_000.0;
    let mut sums = vec![0.0; LEVELS];
    for level in side {
        let distance = (level.price - mid) * sign;
        let index = (distance.max(0.0) / width) as usize;
        match sums.get_mut(index) {
            Some(sum) => *sum += level.quantity,
            None => break,
        }
    }
    sums.into_iter()
        .enumerate()
        .filter(|(_, sum)| *sum > 0.0)
        .map(|(k, sum)| (mid + sign * width * k as f64, sum))
        .collect()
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
