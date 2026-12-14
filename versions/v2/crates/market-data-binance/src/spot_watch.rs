//! Per-stream silence watch of the spot route.
//!
//! The spot route multiplexes `aggTrade` and the best quote on one socket,
//! so one stream can die while the other keeps the socket alive. The
//! watch is consulted after every message; a socket that is silent as a
//! whole is still ended by the route idle bound.
use std::time::{Duration, Instant};

use v2_runtime_core::MarketEvent;

use crate::futures_failure::Failure;

/// Longest silence tolerated on each spot stream. `None` means the
/// stream may be legitimately quiet and is never reported silent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpotSilenceLimits {
    /// The best quote, `depth5@100ms`.
    pub book: Option<Duration>,
    /// `aggTrade`.
    pub trades: Option<Duration>,
}

impl SpotSilenceLimits {
    /// No stream is watched on its own; only the route idle bound applies.
    pub const NONE: Self = Self {
        book: None,
        trades: None,
    };
}

/// Last delivery of each spot stream.
pub(crate) struct SpotWatch {
    limits: SpotSilenceLimits,
    symbol: String,
    last_book: Instant,
    last_trade: Instant,
}

impl SpotWatch {
    /// Starts both clocks at `now`, the subscription instant.
    pub(crate) fn new(limits: SpotSilenceLimits, symbol: &str, now: Instant) -> Self {
        Self {
            limits,
            symbol: symbol.to_ascii_lowercase(),
            last_book: now,
            last_trade: now,
        }
    }

    /// Restarts the clock of the stream that delivered `event`, and no other.
    pub(crate) fn observe(&mut self, event: &MarketEvent, now: Instant) {
        match event {
            MarketEvent::SpotBook(_) => self.last_book = now,
            MarketEvent::SpotTrade(_) => self.last_trade = now,
            _ => {}
        }
    }

    /// Fails as a transport loss once a watched stream exceeded its limit.
    pub(crate) fn check(&self, now: Instant) -> Result<(), Failure> {
        let streams = [
            (crate::SPOT_QUOTE_STREAM, self.limits.book, self.last_book),
            ("aggTrade", self.limits.trades, self.last_trade),
        ];
        for (stream, limit, last_delivery) in streams {
            if let Some(limit) = limit
                && now.saturating_duration_since(last_delivery) > limit
            {
                return Err(Failure::transport(format!(
                    "stream {}@{stream} silent for more than {} ms",
                    self.symbol,
                    limit.as_millis()
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "spot_watch_spec.rs"]
mod spec;
