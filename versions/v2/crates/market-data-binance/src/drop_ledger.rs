//! Per-kind count of events lost at the adapter's bounded queue.
use std::sync::atomic::{AtomicU64, Ordering};

use v2_runtime_core::MarketEvent;

use crate::{BinancePublicAdapter, BinanceSpotAdapter};

mod silence;
pub use silence::{AdapterMonitor, RouteHealth, SilenceRestarts};

/// Events lost at the adapter queue since start, by kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AdapterDrops {
    pub depth: u64,
    pub trades: u64,
    pub mark_prices: u64,
    pub liquidations: u64,
    pub spot_trades: u64,
    pub spot_quotes: u64,
    pub other: u64,
}

impl AdapterDrops {
    /// Every lost event, whatever its kind.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.depth
            + self.trades
            + self.mark_prices
            + self.liquidations
            + self.spot_trades
            + self.spot_quotes
            + self.other
    }
}

/// Lock-free counters written by the worker and read by the consumer.
#[derive(Default)]
pub(crate) struct DropLedger {
    depth: AtomicU64,
    trades: AtomicU64,
    mark_prices: AtomicU64,
    liquidations: AtomicU64,
    spot_trades: AtomicU64,
    spot_quotes: AtomicU64,
    other: AtomicU64,
    /// Restarts caused by a silent stream, kept beside the drops.
    pub(crate) silences: silence::SilenceLedger,
}

impl DropLedger {
    /// Counts one event that could not be queued.
    pub(crate) fn record(&self, event: &MarketEvent) {
        let counter = match event {
            MarketEvent::DepthSnapshot(_) | MarketEvent::Depth(_) => &self.depth,
            MarketEvent::Trade(_) | MarketEvent::AggressorTrade(_) => &self.trades,
            MarketEvent::MarkPrice(_) | MarketEvent::ReferencePrice(_) => &self.mark_prices,
            MarketEvent::Liquidation(_) => &self.liquidations,
            MarketEvent::SpotTrade(_) => &self.spot_trades,
            MarketEvent::SpotBook(_) => &self.spot_quotes,
            MarketEvent::OpenInterest(_) => &self.other,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> AdapterDrops {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        AdapterDrops {
            depth: read(&self.depth),
            trades: read(&self.trades),
            mark_prices: read(&self.mark_prices),
            liquidations: read(&self.liquidations),
            spot_trades: read(&self.spot_trades),
            spot_quotes: read(&self.spot_quotes),
            other: read(&self.other),
        }
    }
}

impl BinancePublicAdapter {
    /// Events this adapter lost at its queue, by kind. Never waits.
    #[must_use]
    pub fn drops(&self) -> AdapterDrops {
        self.telemetry.dropped.snapshot()
    }
}

impl BinanceSpotAdapter {
    /// Events this adapter lost at its queue, by kind. Never waits.
    #[must_use]
    pub fn drops(&self) -> AdapterDrops {
        self.telemetry.dropped.snapshot()
    }
}

#[cfg(test)]
#[path = "drop_ledger_spec.rs"]
mod spec;
