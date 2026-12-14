//! Per-stream count of restarts caused by a silent stream.
//!
//! A watched stream that stays silent past its limit fails the route as a
//! transport loss and the worker reconnects. The recovery already keeps
//! why; this ledger counts how often each stream was the cause, so a
//! consumer can tell a stream that dies every hour from one that never
//! did. Counters are lock-free: written by the worker, read by anyone.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{AdapterDrops, AdapterTelemetry, BinancePublicAdapter, BinanceSpotAdapter};

/// Restarts of a route since start, by the stream whose silence caused it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SilenceRestarts {
    pub depth: u64,
    pub trades: u64,
    pub mark_price: u64,
    pub liquidations: u64,
    /// The spot best bid and offer stream.
    pub book_ticker: u64,
    /// The whole socket was silent past the route idle bound.
    pub route_idle: u64,
}

#[derive(Default)]
pub(crate) struct SilenceLedger {
    depth: AtomicU64,
    trades: AtomicU64,
    mark_price: AtomicU64,
    liquidations: AtomicU64,
    book_ticker: AtomicU64,
    route_idle: AtomicU64,
}

impl SilenceLedger {
    /// Counts the failure described by `detail` when it is a silence; any
    /// other failure is not one and counts nothing.
    pub(crate) fn note(&self, detail: &str) {
        let Some((stream, _)) = detail.split_once(" silent for more than ") else {
            return;
        };
        let counter = match stream {
            "stream" => &self.route_idle,
            // The spot quote stream is a partial book: count it before futures depth.
            name if name.contains("@bookTicker") || name.contains("@depth5") => &self.book_ticker,
            name if name.contains("@depth") => &self.depth,
            name if name.contains("@aggTrade") => &self.trades,
            name if name.contains("@markPrice") => &self.mark_price,
            name if name.contains("@forceOrder") => &self.liquidations,
            _ => return,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> SilenceRestarts {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        SilenceRestarts {
            depth: read(&self.depth),
            trades: read(&self.trades),
            mark_price: read(&self.mark_price),
            liquidations: read(&self.liquidations),
            book_ticker: read(&self.book_ticker),
            route_idle: read(&self.route_idle),
        }
    }
}

/// A reader of the counters of one adapter that outlives no worker and
/// never waits: for a monitor that does not own the adapter.
#[derive(Clone)]
pub struct AdapterMonitor(Arc<AdapterTelemetry>);

impl AdapterMonitor {
    /// A monitor of no adapter: every counter is zero. For a route that
    /// has no worker yet.
    #[must_use]
    pub fn idle() -> Self {
        Self(Arc::new(AdapterTelemetry::default()))
    }

    /// Events lost at the adapter queue, by kind.
    #[must_use]
    pub fn drops(&self) -> AdapterDrops {
        self.0.dropped.snapshot()
    }

    /// Restarts caused by a silent stream, by stream.
    #[must_use]
    pub fn silence_restarts(&self) -> SilenceRestarts {
        self.0.dropped.silences.snapshot()
    }
}

/// What a monitor can tell of the worker behind an adapter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RouteHealth {
    /// No failure is recorded.
    Running,
    /// The latest attempt failed and the worker is retrying.
    Recovering {
        cause: String,
        detail: Option<String>,
    },
    /// The worker exhausted its reconnect budget and ended.
    Dead,
}

impl AdapterMonitor {
    /// The health of the worker as its own counters tell it.
    #[must_use]
    pub fn health(&self) -> RouteHealth {
        if self.0.retries_exhausted.load(Ordering::Acquire) {
            return RouteHealth::Dead;
        }
        match self.0.recovery_explanation() {
            (Some(cause), detail) => RouteHealth::Recovering { cause, detail },
            (None, _) => RouteHealth::Running,
        }
    }

    /// Reconnections since start.
    #[must_use]
    pub fn reconnects(&self) -> u64 {
        self.0.reconnects.load(Ordering::Relaxed)
    }
}

impl BinancePublicAdapter {
    /// A reader of this adapter's loss counters.
    #[must_use]
    pub fn monitor(&self) -> AdapterMonitor {
        AdapterMonitor(Arc::clone(&self.telemetry))
    }
}

impl BinanceSpotAdapter {
    /// A reader of this adapter's loss counters.
    #[must_use]
    pub fn monitor(&self) -> AdapterMonitor {
        AdapterMonitor(Arc::clone(&self.telemetry))
    }
}

#[cfg(test)]
#[path = "silence_spec.rs"]
mod spec;
