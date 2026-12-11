//! Per-stream silence watch for a multiplexed route.
use std::time::{Duration, Instant};

use v2_runtime_core::MarketEvent;

use crate::{Subscription, futures_failure::Failure};

/// A continuously updating diff-depth stream that is silent this long is dead.
///
/// The route subscribes `@depth@100ms`, so 5 s is 50 missed frames. The bound
/// must keep one worst-case recovery inside the study's 30 s native watchdog
/// (see `recovery_budget_spec` in the runtime service).
pub const PUBLIC_DEPTH_IDLE_LIMIT: Duration = Duration::from_secs(5);
/// Mirrors the RPI transport policy establishment and request bounds.
pub const FUTURES_TRANSPORT_TIMEOUT: Duration = Duration::from_secs(5);

/// Longest silence tolerated on each stream of a route. `None` means the
/// stream may be legitimately quiet and is never reported silent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StreamSilenceLimits {
    pub depth: Option<Duration>,
    pub trades: Option<Duration>,
    pub mark_price: Option<Duration>,
    pub liquidations: Option<Duration>,
}

impl StreamSilenceLimits {
    /// No stream is watched on its own; only the route idle bound applies.
    pub const NONE: Self = Self {
        depth: None,
        trades: None,
        mark_price: None,
        liquidations: None,
    };
}

impl StreamSilenceLimits {
    fn limit(&self, subscription: Subscription) -> Option<Duration> {
        match subscription {
            Subscription::Depth => self.depth,
            Subscription::Trades => self.trades,
            Subscription::MarkPrice | Subscription::Funding => self.mark_price,
            Subscription::Liquidations => self.liquidations,
        }
    }
}

/// Stream that carried `event`; `Funding` shares the mark-price stream.
fn stream_of(event: &MarketEvent) -> Option<Subscription> {
    match event {
        MarketEvent::Trade(_) | MarketEvent::AggressorTrade(_) => Some(Subscription::Trades),
        MarketEvent::DepthSnapshot(_) | MarketEvent::Depth(_) => Some(Subscription::Depth),
        MarketEvent::MarkPrice(_) | MarketEvent::ReferencePrice(_) => Some(Subscription::MarkPrice),
        MarketEvent::Liquidation(_) => Some(Subscription::Liquidations),
        MarketEvent::OpenInterest(_) | MarketEvent::SpotTrade(_) | MarketEvent::SpotBook(_) => None,
    }
}

struct Watched {
    stream: Subscription,
    name: String,
    limit: Duration,
    last_delivery: Instant,
}

/// Last delivery of every subscribed stream that has a limit.
pub(crate) struct StreamWatch {
    watched: Vec<Watched>,
}

impl StreamWatch {
    /// Starts every watched stream's clock at `now`, the subscription instant.
    pub(crate) fn new(
        limits: &StreamSilenceLimits,
        subscriptions: &[Subscription],
        symbol: &str,
        now: Instant,
    ) -> Self {
        let mut watched: Vec<Watched> = Vec::with_capacity(subscriptions.len());
        for subscription in subscriptions {
            let stream = match subscription {
                Subscription::Funding => Subscription::MarkPrice,
                other => *other,
            };
            if let Some(limit) = limits.limit(stream)
                && watched.iter().all(|entry| entry.stream != stream)
            {
                watched.push(Watched {
                    stream,
                    name: stream.stream_name(symbol),
                    limit,
                    last_delivery: now,
                });
            }
        }
        Self { watched }
    }

    /// Restarts the clock of the stream that delivered `event`, and no other.
    pub(crate) fn observe(&mut self, event: &MarketEvent, now: Instant) {
        let stream = stream_of(event);
        for entry in &mut self.watched {
            if Some(entry.stream) == stream {
                entry.last_delivery = now;
            }
        }
    }

    /// Fails as a transport loss once any watched stream exceeded its limit.
    pub(crate) fn check(&self, now: Instant) -> Result<(), Failure> {
        for entry in &self.watched {
            if now.saturating_duration_since(entry.last_delivery) > entry.limit {
                return Err(Failure::transport(format!(
                    "stream {} silent for more than {} ms",
                    entry.name,
                    entry.limit.as_millis()
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "stream_watch_spec.rs"]
mod spec;
