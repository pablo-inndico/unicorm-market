use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use super::{
    super::mapper,
    plan::{ReferenceFamily, ReferencePlan, ReferenceTransportKey},
};
use v2_market_observation::{SampledSourceReason, SampledSourceState, TypedObservation};

mod lane;
use lane::apply_latest_plan;

pub(crate) trait ReferenceSampler: Send {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64);
    fn poll(&mut self) -> Result<Option<TypedObservation>, String>;
    fn status(&self) -> Option<ReferenceSamplerStatus> {
        None
    }
    fn shutdown(&mut self) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReferenceSamplerStatus {
    pub(crate) state: SampledSourceState,
    pub(crate) reason: SampledSourceReason,
    pub(crate) source_revision: u64,
    pub(crate) source_fingerprint: u64,
    pub(crate) sampler_generation: u64,
    pub(crate) request_sequence: u64,
    pub(crate) requests: u64,
    pub(crate) provider_weight: u64,
    pub(crate) rate_limits: u64,
    pub(crate) queue_depth: usize,
    pub(crate) queue_high_water: usize,
    pub(crate) dropped_outputs: u64,
    pub(crate) backoff_us: u64,
}

pub(crate) trait ReferenceSamplerFactory: Send + Sync + 'static {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        source_generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReferencePlanPublishOutcome {
    Published,
    Replaced,
    Contended,
    Disconnected,
}

impl ReferencePlanPublishOutcome {
    #[cfg(test)]
    pub(crate) fn accepted(self) -> bool {
        matches!(self, Self::Published | Self::Replaced)
    }
}

struct LaneMailbox {
    latest: Mutex<Option<ReferencePlan>>,
    wake: Condvar,
    connected: AtomicBool,
    high_water: AtomicUsize,
}

impl LaneMailbox {
    fn new() -> Self {
        Self {
            latest: Mutex::new(None),
            wake: Condvar::new(),
            connected: AtomicBool::new(true),
            high_water: AtomicUsize::new(0),
        }
    }

    fn take_latest(&self) -> Option<ReferencePlan> {
        self.latest.try_lock().ok()?.take()
    }

    fn wait_latest(&self, running: &AtomicBool) -> Option<ReferencePlan> {
        let mut latest = self.latest.lock().ok()?;
        if latest.is_none() && running.load(Ordering::Acquire) {
            let result = self
                .wake
                .wait_timeout(latest, Duration::from_millis(1))
                .ok()?;
            latest = result.0;
        }
        latest.take()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReferenceSupervisorStop {
    pub(crate) orphan_lanes: usize,
}

pub(crate) struct ReferenceSourceSupervisor {
    funding: Arc<LaneMailbox>,
    basis: Arc<LaneMailbox>,
    running: Arc<AtomicBool>,
    joins: Mutex<Vec<JoinHandle<()>>>,
}

impl ReferenceSourceSupervisor {
    pub(crate) fn start(factory: Arc<dyn ReferenceSamplerFactory>) -> Result<Self, String> {
        let funding = Arc::new(LaneMailbox::new());
        let basis = Arc::new(LaneMailbox::new());
        let running = Arc::new(AtomicBool::new(true));
        let mut joins: Vec<JoinHandle<()>> = Vec::with_capacity(2);
        for (family, mailbox) in [
            (ReferenceFamily::FundingPolicy, Arc::clone(&funding)),
            (ReferenceFamily::ProviderBasis, Arc::clone(&basis)),
        ] {
            let lane_running = Arc::clone(&running);
            let lane_factory = Arc::clone(&factory);
            let name = match family {
                ReferenceFamily::FundingPolicy => "v2-reference-funding-policy",
                ReferenceFamily::ProviderBasis => "v2-reference-provider-basis",
            };
            let join = match thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || supervise_lane(family, mailbox, lane_factory, lane_running))
            {
                Ok(join) => join,
                Err(error) => {
                    running.store(false, Ordering::Release);
                    funding.wake.notify_all();
                    basis.wake.notify_all();
                    for join in joins {
                        let _ = join.join();
                    }
                    return Err(error.to_string());
                }
            };
            joins.push(join);
        }
        Ok(Self {
            funding,
            basis,
            running,
            joins: Mutex::new(joins),
        })
    }

    pub(crate) fn try_publish(&self, plan: ReferencePlan) -> ReferencePlanPublishOutcome {
        if !self.running.load(Ordering::Acquire) {
            return ReferencePlanPublishOutcome::Disconnected;
        }
        try_publish_mailboxes(&self.funding, &self.basis, plan)
    }

    pub(crate) fn stop(&self) -> ReferenceSupervisorStop {
        self.running.store(false, Ordering::Release);
        self.funding.wake.notify_all();
        self.basis.wake.notify_all();
        let orphan_lanes = self.joins.lock().map_or(2, |mut joins| {
            let mut orphans = 0;
            for join in joins.drain(..) {
                orphans += usize::from(join.join().is_err());
            }
            orphans
        });
        ReferenceSupervisorStop { orphan_lanes }
    }
}

impl Drop for ReferenceSourceSupervisor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn try_publish_mailboxes(
    funding_mailbox: &LaneMailbox,
    basis_mailbox: &LaneMailbox,
    plan: ReferencePlan,
) -> ReferencePlanPublishOutcome {
    if !funding_mailbox.connected.load(Ordering::Acquire)
        || !basis_mailbox.connected.load(Ordering::Acquire)
    {
        return ReferencePlanPublishOutcome::Disconnected;
    }
    let Ok(mut funding) = funding_mailbox.latest.try_lock() else {
        return ReferencePlanPublishOutcome::Contended;
    };
    let Ok(mut basis) = basis_mailbox.latest.try_lock() else {
        return ReferencePlanPublishOutcome::Contended;
    };
    let replaced = funding.is_some() || basis.is_some();
    *funding = Some(plan.clone());
    *basis = Some(plan);
    funding_mailbox.high_water.store(1, Ordering::Release);
    basis_mailbox.high_water.store(1, Ordering::Release);
    drop(basis);
    drop(funding);
    funding_mailbox.wake.notify_one();
    basis_mailbox.wake.notify_one();
    if replaced {
        ReferencePlanPublishOutcome::Replaced
    } else {
        ReferencePlanPublishOutcome::Published
    }
}

fn supervise_lane(
    family: ReferenceFamily,
    mailbox: Arc<LaneMailbox>,
    factory: Arc<dyn ReferenceSamplerFactory>,
    running: Arc<AtomicBool>,
) {
    let mut active: Option<Box<dyn ReferenceSampler>> = None;
    let mut active_key: Option<ReferenceTransportKey> = None;
    let mut target: Option<ReferencePlan> = None;
    let mut source_generation = 0_u64;
    let mut last_status: Option<ReferenceSamplerStatus> = None;
    while running.load(Ordering::Acquire) {
        if let Some(plan) = mailbox.wait_latest(&running) {
            apply_latest_plan(
                family,
                &mailbox,
                factory.as_ref(),
                plan,
                &mut active,
                &mut active_key,
                &mut target,
                &mut source_generation,
                &mut last_status,
            );
        }
        if let (Some(sampler), Some(plan)) = (active.as_mut(), target.as_ref()) {
            let polled = sampler.poll();
            let status = sampler.status();
            match polled {
                Ok(Some(observation)) => {
                    let is_quality = matches!(
                        observation.payload,
                        v2_market_observation::ObservationPayload::ReferenceSourceQuality(_)
                    );
                    publish_observation(plan, observation);
                    if !is_quality {
                        if let Some(status) = status {
                            publish_status(family, plan, status);
                        }
                    }
                    last_status = status;
                }
                Ok(None) => {
                    if status.is_some() && status != last_status {
                        publish_status(family, plan, status.expect("checked source status"));
                        last_status = status;
                    }
                }
                Err(_) => {
                    if let Some(mut status) = status {
                        status.state = SampledSourceState::Unavailable;
                        if status.reason == SampledSourceReason::None {
                            status.reason = SampledSourceReason::WorkerDisconnected;
                        }
                        publish_status(family, plan, status);
                        last_status = Some(status);
                    }
                }
            }
        }
    }
    if let Some(mut sampler) = active {
        let _ = sampler.shutdown();
    }
    mailbox.connected.store(false, Ordering::Release);
}

fn publish_status(family: ReferenceFamily, plan: &ReferencePlan, status: ReferenceSamplerStatus) {
    if let Some(observation) = super::quality_observation(family, &plan.settings, status) {
        publish_observation(plan, observation);
    }
}

fn publish_observation(plan: &ReferencePlan, observation: TypedObservation) {
    if let Some(ingress) = plan.ingress.as_ref()
        && let Some(item) = mapper::direct_work_item(observation, &plan.settings)
    {
        let _ = ingress.try_publish(item);
    }
}

#[cfg(test)]
#[path = "supervisor_test_support.rs"]
mod test_support;
