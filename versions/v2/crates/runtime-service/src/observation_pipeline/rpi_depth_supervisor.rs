use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_data_binance::rpi_depth::RpiDepthConfig;
use v2_runtime_core::SharedSettingsSnapshot;

use super::rpi_depth_recorder::RpiDepthRecorderContext;
use super::rpi_depth_source::project_rpi_depth_config;
use super::rpi_depth_status::{RpiDepthStateCache, RpiDepthStateCacheRead};

#[derive(Clone)]
pub(crate) struct RpiDepthPlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) config: Option<RpiDepthConfig>,
}

impl RpiDepthPlan {
    pub(crate) fn from_settings(settings: SharedSettingsSnapshot) -> Self {
        let config = project_rpi_depth_config(&settings);
        Self { settings, config }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.settings.revision()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RpiDepthPlanChange {
    NoChange,
    ProvenanceOnly,
    OwnerPolicy,
    TransportProjection,
    Disable,
}

pub(crate) fn classify_rpi_depth_plan(
    active: Option<&RpiDepthPlan>,
    desired: &RpiDepthPlan,
) -> RpiDepthPlanChange {
    let Some(desired_config) = desired.config.as_ref() else {
        return RpiDepthPlanChange::Disable;
    };
    let Some(active) = active else {
        return RpiDepthPlanChange::TransportProjection;
    };
    let Some(active_config) = active.config.as_ref() else {
        return RpiDepthPlanChange::TransportProjection;
    };
    if active.revision() == desired.revision()
        && active.settings.fingerprint() == desired.settings.fingerprint()
    {
        return RpiDepthPlanChange::NoChange;
    }
    if !same_transport(active_config, desired_config) {
        return RpiDepthPlanChange::TransportProjection;
    }
    if !same_owner_policy(&active.settings, &desired.settings) {
        return RpiDepthPlanChange::OwnerPolicy;
    }
    RpiDepthPlanChange::ProvenanceOnly
}

fn same_transport(active: &RpiDepthConfig, desired: &RpiDepthConfig) -> bool {
    active.identity.symbol == desired.identity.symbol
        && active.identity.pair == desired.identity.pair
        && active.identity.market_family == desired.identity.market_family
        && active.websocket_endpoint == desired.websocket_endpoint
        && active.exchange_info_endpoint == desired.exchange_info_endpoint
        && active.snapshot_endpoint == desired.snapshot_endpoint
        && active.reconnect_limit == desired.reconnect_limit
        && active.reconnect_backoff == desired.reconnect_backoff
        && active.transport == desired.transport
}

fn same_owner_policy(active: &SharedSettingsSnapshot, desired: &SharedSettingsSnapshot) -> bool {
    let active = active.candidate();
    let desired = desired.candidate();
    active.stale_after_us == desired.stale_after_us
        && active.observation_policy.depth_queue_capacity
            == desired.observation_policy.depth_queue_capacity
        && active.observation_policy.loss_lineage_capacity
            == desired.observation_policy.loss_lineage_capacity
        && active.observation_policy.companion_recording_enabled
            == desired.observation_policy.companion_recording_enabled
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RpiDepthPlanPublishOutcome {
    Published,
    Replaced,
    Contended,
    Disconnected,
}

struct MailboxState {
    latest: Mutex<Option<RpiDepthPlan>>,
    depth: AtomicUsize,
    replacements: AtomicU64,
    contention: AtomicU64,
    connected: AtomicBool,
}

#[derive(Clone)]
pub(crate) struct RpiDepthPlanSender(Arc<MailboxState>);
pub(crate) struct RpiDepthPlanReceiver(Arc<MailboxState>);

pub(crate) struct RpiDepthPlanMailbox;

impl RpiDepthPlanMailbox {
    pub(crate) fn channel() -> (RpiDepthPlanSender, RpiDepthPlanReceiver) {
        let state = Arc::new(MailboxState {
            latest: Mutex::new(None),
            depth: AtomicUsize::new(0),
            replacements: AtomicU64::new(0),
            contention: AtomicU64::new(0),
            connected: AtomicBool::new(true),
        });
        (
            RpiDepthPlanSender(Arc::clone(&state)),
            RpiDepthPlanReceiver(state),
        )
    }
}

impl RpiDepthPlanSender {
    pub(crate) fn try_publish(&self, plan: RpiDepthPlan) -> RpiDepthPlanPublishOutcome {
        if !self.0.connected.load(Ordering::Acquire) {
            return RpiDepthPlanPublishOutcome::Disconnected;
        }
        let Ok(mut latest) = self.0.latest.try_lock() else {
            self.0.contention.fetch_add(1, Ordering::Relaxed);
            return RpiDepthPlanPublishOutcome::Contended;
        };
        let replaced = latest.replace(plan).is_some();
        self.0.depth.store(1, Ordering::Release);
        if replaced {
            self.0.replacements.fetch_add(1, Ordering::Relaxed);
            RpiDepthPlanPublishOutcome::Replaced
        } else {
            RpiDepthPlanPublishOutcome::Published
        }
    }
}

impl RpiDepthPlanReceiver {
    pub(crate) fn try_latest(&mut self) -> Option<RpiDepthPlan> {
        let mut latest = self.0.latest.try_lock().ok()?;
        let value = latest.take();
        if value.is_some() {
            self.0.depth.store(0, Ordering::Release);
        }
        value
    }
}

impl Drop for RpiDepthPlanReceiver {
    fn drop(&mut self) {
        self.0.connected.store(false, Ordering::Release);
    }
}

pub(crate) trait RpiDepthTransport: Send {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64);
    fn poll(&self) -> Option<v2_market_data_binance::rpi_depth::RpiDepthPayload>;
    fn try_status(&self) -> Option<RpiDepthTransportStatus> {
        None
    }
    fn stop(&mut self);
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct RpiDepthTransportStatus {
    pub(crate) generation: u64,
    pub(crate) recoveries: u64,
    pub(crate) failure_reason: Option<Arc<str>>,
}

pub(crate) trait RpiDepthTransportFactory: Send + Sync + 'static {
    fn start(&self, config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RpiDepthSupervisorStop {
    pub(crate) elapsed: Duration,
    pub(crate) orphan_workers: usize,
}

pub(crate) struct RpiDepthSupervisor {
    sender: RpiDepthPlanSender,
    #[allow(dead_code)]
    applied_revision: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    join: Mutex<Option<thread::JoinHandle<()>>>,
    #[allow(dead_code)]
    cache: RpiDepthStateCache,
}

impl RpiDepthSupervisor {
    pub(crate) fn start_linked(
        factory: Arc<dyn RpiDepthTransportFactory>,
        recorder_context: RpiDepthRecorderContext,
    ) -> Self {
        let (sender, mut receiver) = RpiDepthPlanMailbox::channel();
        let running = Arc::new(AtomicBool::new(true));
        let applied_revision = Arc::new(AtomicU64::new(0));
        let thread_running = Arc::clone(&running);
        let thread_revision = Arc::clone(&applied_revision);
        let cache = RpiDepthStateCache::default();
        let thread_cache = cache.clone();
        let join = thread::Builder::new()
            .name("v2-rpi-depth-supervisor".to_owned())
            .spawn(move || {
                super::rpi_depth_owner::supervise(
                    &mut receiver,
                    factory,
                    &thread_running,
                    &thread_revision,
                    thread_cache,
                    recorder_context,
                );
            })
            .expect("RPI supervisor must start");
        Self {
            sender,
            applied_revision,
            running,
            join: Mutex::new(Some(join)),
            cache,
        }
    }

    pub(crate) fn try_publish(
        &self,
        settings: SharedSettingsSnapshot,
    ) -> RpiDepthPlanPublishOutcome {
        self.sender
            .try_publish(RpiDepthPlan::from_settings(settings))
    }

    pub(crate) fn try_snapshot(&self) -> RpiDepthStateCacheRead {
        self.cache.try_read()
    }

    pub(crate) fn stop(&self) -> RpiDepthSupervisorStop {
        let started = Instant::now();
        self.running.store(false, Ordering::Release);
        let orphan_workers = self
            .join
            .lock()
            .ok()
            .and_then(|mut join| join.take())
            .map_or(0, |join| usize::from(join.join().is_err()));
        RpiDepthSupervisorStop {
            elapsed: started.elapsed(),
            orphan_workers,
        }
    }
}

impl Drop for RpiDepthSupervisor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
#[path = "rpi_depth_supervisor_test_support.rs"]
mod test_support;
