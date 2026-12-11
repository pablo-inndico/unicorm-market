//! Explicit worker health, so a consumer never mistakes a dead route for a
//! quiet one.
use std::sync::atomic::Ordering;

use crate::{BinancePublicAdapter, ConnectionState, ParsedFuturesEvent};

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

impl BinancePublicAdapter {
    /// Current worker health. Never waits for the network worker.
    #[must_use]
    pub fn health(&self) -> AdapterHealth {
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
            None if self.status.state == ConnectionState::Connecting => AdapterHealth::Connecting,
            None => AdapterHealth::Running,
        }
    }

    /// Outcome of a poll that found the queue empty: a live or owner-stopped
    /// worker is merely quiet; a worker that ended on its own is an error.
    pub(crate) fn quiet_or_dead(
        &mut self,
        disconnected: bool,
    ) -> Result<Option<ParsedFuturesEvent>, String> {
        let reason = self.death_reason(disconnected);
        if disconnected || reason.is_some() {
            self.status.state = ConnectionState::Unavailable;
            self.status.reason = Some("worker disconnected".to_owned());
        }
        reason.map_or(Ok(None), Err)
    }

    /// Why the worker will deliver nothing more, unless its owner stopped it.
    fn death_reason(&self, disconnected: bool) -> Option<String> {
        let gone = disconnected || self.status.state == ConnectionState::Unavailable;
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

impl Drop for BinancePublicAdapter {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "adapter_health_spec.rs"]
mod spec;
