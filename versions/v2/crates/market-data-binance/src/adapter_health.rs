//! Explicit worker health, so a consumer never mistakes a dead route for a
//! quiet one.
use std::sync::atomic::{AtomicBool, Ordering};

use v2_runtime_core::MarketEvent;

use crate::{
    AdapterStatus, AdapterTelemetry, BinancePublicAdapter, BinanceSpotAdapter, ConnectionState,
    ParsedFuturesEvent,
};

/// What the network worker behind an adapter is able to do right now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AdapterHealth {
    /// Started; no event delivered and no failure recorded yet.
    Connecting,
    /// Delivering events.
    Running,
    /// The latest attempt failed and the worker is retrying.
    Recovering {
        cause: String,
        detail: Option<String>,
        attempts: u64,
    },
    /// The worker ended on its own and will deliver nothing more.
    Dead { reason: String },
    /// The owner asked the worker to stop.
    Stopped,
}

/// What both adapters know about their worker without waiting for it.
struct WorkerView<'a> {
    telemetry: &'a AdapterTelemetry,
    stop: &'a AtomicBool,
    state: &'a ConnectionState,
}

impl WorkerView<'_> {
    fn health(&self) -> AdapterHealth {
        if let Some(reason) = self.death_reason(false) {
            return AdapterHealth::Dead { reason };
        }
        if self.stop.load(Ordering::Acquire) {
            return AdapterHealth::Stopped;
        }
        let (cause, detail) = self.telemetry.recovery_explanation();
        match cause {
            Some(cause) => AdapterHealth::Recovering {
                cause,
                detail,
                attempts: self.telemetry.recovery_attempts.load(Ordering::Relaxed),
            },
            None if *self.state == ConnectionState::Connecting => AdapterHealth::Connecting,
            None => AdapterHealth::Running,
        }
    }

    /// Why the worker will deliver nothing more, unless its owner stopped it.
    fn death_reason(&self, disconnected: bool) -> Option<String> {
        let gone = disconnected || *self.state == ConnectionState::Unavailable;
        if self.telemetry.retries_exhausted.load(Ordering::Acquire) {
            let (cause, detail) = self.telemetry.recovery_explanation();
            Some(format!(
                "reconnect budget exhausted after {} attempt(s): {}: {}",
                self.telemetry.recovery_attempts.load(Ordering::Relaxed),
                cause.as_deref().unwrap_or("unknown"),
                detail.as_deref().unwrap_or("no detail"),
            ))
        } else if gone && !self.stop.load(Ordering::Acquire) {
            Some("worker ended without exhausting its reconnect budget".to_owned())
        } else {
            None
        }
    }
}

/// Outcome of a poll that found the queue empty: a live or owner-stopped
/// worker is merely quiet; a worker that ended on its own is an error.
fn quiet_or_dead<T>(
    telemetry: &AdapterTelemetry,
    stop: &AtomicBool,
    status: &mut AdapterStatus,
    disconnected: bool,
    gone_reason: &str,
) -> Result<Option<T>, String> {
    let view = WorkerView {
        telemetry,
        stop,
        state: &status.state,
    };
    let reason = view.death_reason(disconnected);
    if disconnected || reason.is_some() {
        status.state = ConnectionState::Unavailable;
        status.reason = Some(gone_reason.to_owned());
    }
    reason.map_or(Ok(None), Err)
}

macro_rules! worker_health {
    ($adapter:ty, $event:ty, $gone_reason:literal) => {
        impl $adapter {
            /// Current worker health. Never waits for the network worker.
            #[must_use]
            pub fn health(&self) -> AdapterHealth {
                let view = WorkerView {
                    telemetry: &self.telemetry,
                    stop: &self.stop,
                    state: &self.status.state,
                };
                view.health()
            }

            /// Empty-queue outcome of a poll: quiet, or the death reason.
            pub(crate) fn quiet_or_dead(
                &mut self,
                disconnected: bool,
            ) -> Result<Option<$event>, String> {
                let (telemetry, stop) = (&self.telemetry, &self.stop);
                quiet_or_dead(
                    telemetry,
                    stop,
                    &mut self.status,
                    disconnected,
                    $gone_reason,
                )
            }
        }
    };
}

worker_health!(
    BinancePublicAdapter,
    ParsedFuturesEvent,
    "worker disconnected"
);
worker_health!(BinanceSpotAdapter, MarketEvent, "spot worker disconnected");

impl Drop for BinancePublicAdapter {
    fn drop(&mut self) {
        self.stop();
    }
}

impl BinanceSpotAdapter {
    /// Asks the network worker to stop; a later poll is quiet, not an error.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "adapter_health_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "spot_health_spec.rs"]
mod spot_spec;
