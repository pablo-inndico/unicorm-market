use std::{
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use v2_market_data_binance::HistoricalOpenInterestStatus;
use v2_runtime_core::SharedSettingsSnapshot;

use super::super::ingress::ObservationIngress;
use super::super::open_interest_audit::OpenInterestAuditIngress;

mod retirement;
mod runner;
use retirement::RetirementLedger;
mod transport;

#[derive(Clone)]
pub(crate) struct OpenInterestHistoryPlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) ingress: Option<ObservationIngress>,
    pub(super) audit: Option<OpenInterestAuditIngress>,
}

impl OpenInterestHistoryPlan {
    pub(crate) fn new(
        settings: SharedSettingsSnapshot,
        ingress: Option<ObservationIngress>,
    ) -> Self {
        Self {
            settings,
            ingress,
            audit: None,
        }
    }

    pub(crate) fn with_audit(mut self, audit: Option<OpenInterestAuditIngress>) -> Self {
        self.audit = audit;
        self
    }

    pub(super) fn key(&self) -> HistoryTransportKey {
        HistoryTransportKey {
            enabled: self
                .settings
                .candidate()
                .observation_policy
                .historical_open_interest_sampler,
            pair: self.settings.pair().as_str().to_owned(),
            recovery_backoff_us: self.settings.candidate().recovery_backoff_us,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HistoryTransportKey {
    pub(super) enabled: bool,
    pub(super) pair: String,
    pub(super) recovery_backoff_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HistoryPlanPublishOutcome {
    Published,
    Replaced,
    Contended,
    Disconnected,
}

const fn is_start_failure(enabled: bool, active: bool, ever_started: bool) -> bool {
    enabled && !active && !ever_started
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HistorySupervisorStatus {
    pub(crate) enabled: bool,
    pub(crate) generation: u64,
    pub(crate) start_failed: bool,
    pub(crate) settings: Option<SharedSettingsSnapshot>,
    pub(crate) worker: Option<HistoricalOpenInterestStatus>,
    pub(crate) requests: u64,
    pub(crate) rate_limits: u64,
    pub(crate) dropped_rows: u64,
    pub(crate) retirement: RetirementLedger,
}

impl PartialEq for HistorySupervisorStatus {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self.generation == other.generation
            && self.start_failed == other.start_failed
            && self.worker == other.worker
            && self.requests == other.requests
            && self.rate_limits == other.rate_limits
            && self.dropped_rows == other.dropped_rows
            && self.retirement == other.retirement
            && match (&self.settings, &other.settings) {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct HistoricalSourceTotals {
    requests: u64,
    rate_limits: u64,
    dropped_rows: u64,
}

impl HistoricalSourceTotals {
    pub(super) fn retire(&mut self, status: &HistoricalOpenInterestStatus) {
        self.requests = self.requests.saturating_add(status.worker.requests);
        self.rate_limits = self.rate_limits.saturating_add(status.worker.rate_limits);
        self.dropped_rows = self.dropped_rows.saturating_add(status.dropped_rows);
    }

    pub(super) fn combined(self, active: Option<&HistoricalOpenInterestStatus>) -> (u64, u64, u64) {
        active.map_or(
            (self.requests, self.rate_limits, self.dropped_rows),
            |status| {
                (
                    self.requests.saturating_add(status.worker.requests),
                    self.rate_limits.saturating_add(status.worker.rate_limits),
                    self.dropped_rows.saturating_add(status.dropped_rows),
                )
            },
        )
    }
}

pub(super) struct Mailbox {
    pub(super) latest: Mutex<Option<OpenInterestHistoryPlan>>,
    pub(super) wake: Condvar,
}

pub(crate) struct OpenInterestHistorySupervisor {
    mailbox: Arc<Mailbox>,
    running: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
    status: Arc<RwLock<HistorySupervisorStatus>>,
}

impl OpenInterestHistorySupervisor {
    pub(crate) fn start() -> Result<Self, String> {
        let mailbox = Arc::new(Mailbox {
            latest: Mutex::new(None),
            wake: Condvar::new(),
        });
        let running = Arc::new(AtomicBool::new(true));
        let worker_mailbox = Arc::clone(&mailbox);
        let worker_running = Arc::clone(&running);
        let status = Arc::new(RwLock::new(HistorySupervisorStatus::default()));
        let worker_status = Arc::clone(&status);
        let join = thread::Builder::new()
            .name("v2-open-interest-history".to_owned())
            .spawn(move || runner::supervise(worker_mailbox, worker_running, worker_status))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            mailbox,
            running,
            join: Mutex::new(Some(join)),
            status,
        })
    }

    pub(crate) fn status(&self) -> Option<HistorySupervisorStatus> {
        match self.status.try_read() {
            Ok(status) => Some(status.clone()),
            Err(std::sync::TryLockError::Poisoned(poison)) => Some(poison.into_inner().clone()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    pub(crate) fn try_publish(&self, plan: OpenInterestHistoryPlan) -> HistoryPlanPublishOutcome {
        if !self.running.load(Ordering::Acquire) {
            return HistoryPlanPublishOutcome::Disconnected;
        }
        let Ok(mut latest) = self.mailbox.latest.try_lock() else {
            return HistoryPlanPublishOutcome::Contended;
        };
        let replaced = latest.replace(plan).is_some();
        drop(latest);
        self.mailbox.wake.notify_one();
        if replaced {
            HistoryPlanPublishOutcome::Replaced
        } else {
            HistoryPlanPublishOutcome::Published
        }
    }

    fn stop(&self) {
        self.running.store(false, Ordering::Release);
        self.mailbox.wake.notify_all();
        if let Ok(mut join) = self.join.lock()
            && let Some(join) = join.take()
        {
            let _ = join.join();
        }
    }
}

impl Drop for OpenInterestHistorySupervisor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod spec;

#[cfg(test)]
pub(crate) mod controlled_spec;
