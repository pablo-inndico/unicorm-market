use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_market_data_binance::{
    FundingPolicyDisposition, FundingPolicySample, ProviderBasisResponse,
};
use v2_market_observation::{
    ObservationFamily, ObservationPayload, SampledSourceReason, SampledSourceState,
    TypedObservation,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

use super::reference_source::{
    basis_observation, funding_observation,
    plan::{ReferenceFamily, ReferencePlan},
    supervisor::{
        ReferencePlanPublishOutcome, ReferenceSampler, ReferenceSamplerFactory,
        ReferenceSamplerStatus, ReferenceSourceSupervisor,
    },
};

#[derive(Default)]
struct Probe {
    starts: [AtomicUsize; 2],
    stops: [AtomicUsize; 2],
    active: [AtomicUsize; 2],
    polls: [AtomicUsize; 2],
    applied_revision: [AtomicU64; 2],
    fail_start: [AtomicBool; 2],
    stall_stop: [AtomicBool; 2],
    stopping: [AtomicBool; 2],
    release: (Mutex<bool>, Condvar),
}

impl Probe {
    fn index(family: ReferenceFamily) -> usize {
        match family {
            ReferenceFamily::FundingPolicy => 0,
            ReferenceFamily::ProviderBasis => 1,
        }
    }

    fn wait_until(&self, predicate: impl Fn() -> bool, message: &str) {
        let started = Instant::now();
        while !predicate() {
            assert!(started.elapsed() < Duration::from_secs(2), "{message}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn release_stops(&self) {
        *self.release.0.lock().expect("release lock") = true;
        self.release.1.notify_all();
    }
}

struct ProbeFactory(Arc<Probe>);

struct ReleaseStopsOnDrop(Arc<Probe>);

impl Drop for ReleaseStopsOnDrop {
    fn drop(&mut self) {
        self.0.release_stops();
    }
}

impl ReferenceSamplerFactory for ProbeFactory {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        source_generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        let index = Probe::index(family);
        if self.0.fail_start[index].load(Ordering::Acquire) {
            return Err("injected family-local start failure".to_owned());
        }
        self.0.starts[index].fetch_add(1, Ordering::AcqRel);
        self.0.active[index].fetch_add(1, Ordering::AcqRel);
        self.0.applied_revision[index].store(plan.revision(), Ordering::Release);
        Ok(Box::new(ProbeSampler {
            family,
            probe: Arc::clone(&self.0),
            stopped: false,
            revision: plan.revision(),
            fingerprint: plan.fingerprint(),
            source_generation,
            pending: true,
        }))
    }
}

struct ProbeSampler {
    family: ReferenceFamily,
    probe: Arc<Probe>,
    stopped: bool,
    revision: u64,
    fingerprint: u64,
    source_generation: u64,
    pending: bool,
}

#[derive(Default)]
struct StaleProbe {
    release: AtomicBool,
    polled: AtomicBool,
    started_revision: AtomicU64,
    updated_revision: AtomicU64,
}

struct StaleFactory(Arc<StaleProbe>);

impl ReferenceSamplerFactory for StaleFactory {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        _source_generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        if family == ReferenceFamily::ProviderBasis {
            return Err("provider basis disabled in stale-response proof".to_owned());
        }
        self.0
            .started_revision
            .store(plan.revision(), Ordering::Release);
        Ok(Box::new(StaleSampler {
            probe: Arc::clone(&self.0),
            old_revision: plan.revision(),
            old_fingerprint: plan.fingerprint(),
        }))
    }
}

struct StaleSampler {
    probe: Arc<StaleProbe>,
    old_revision: u64,
    old_fingerprint: u64,
}

struct RuntimeFailureFactory;

impl ReferenceSamplerFactory for RuntimeFailureFactory {
    fn start(
        &self,
        _family: ReferenceFamily,
        plan: &ReferencePlan,
        source_generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        Ok(Box::new(RuntimeFailureSampler {
            status: ReferenceSamplerStatus {
                state: SampledSourceState::Unavailable,
                reason: SampledSourceReason::RuntimeStartFailed,
                source_revision: plan.revision(),
                source_fingerprint: plan.fingerprint(),
                sampler_generation: source_generation,
                request_sequence: 0,
                requests: 0,
                provider_weight: 0,
                rate_limits: 0,
                queue_depth: 0,
                queue_high_water: 0,
                dropped_outputs: 0,
                backoff_us: 0,
            },
        }))
    }
}

struct RuntimeFailureSampler {
    status: ReferenceSamplerStatus,
}

impl ReferenceSampler for RuntimeFailureSampler {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.status.source_revision = revision;
        self.status.source_fingerprint = fingerprint;
    }

    fn poll(&mut self) -> Result<Option<TypedObservation>, String> {
        Err("sampled worker disconnected after runtime startup failure".to_owned())
    }

    fn status(&self) -> Option<ReferenceSamplerStatus> {
        Some(self.status)
    }

    fn shutdown(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl ReferenceSampler for StaleSampler {
    fn update_provenance(&mut self, revision: u64, _fingerprint: u64) {
        self.probe
            .updated_revision
            .store(revision, Ordering::Release);
    }

    fn poll(&mut self) -> Result<Option<TypedObservation>, String> {
        if !self.probe.release.load(Ordering::Acquire)
            || self.probe.polled.swap(true, Ordering::AcqRel)
        {
            return Ok(None);
        }
        Ok(funding_observation(FundingPolicyDisposition::Reported(
            FundingPolicySample {
                symbol: "BTCUSDT".to_owned(),
                adjusted_rate_cap: 0.01,
                adjusted_rate_floor: -0.01,
                funding_interval_hours: 8,
                request_started_us: 1,
                received_at_us: 2,
                source_revision: self.old_revision,
                source_fingerprint: self.old_fingerprint,
                sampler_generation: 1,
                request_sequence: 1,
            },
        )))
    }

    fn shutdown(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl ReferenceSampler for ProbeSampler {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.revision = revision;
        self.fingerprint = fingerprint;
        self.pending = true;
        self.probe.applied_revision[Probe::index(self.family)].store(revision, Ordering::Release);
    }

    fn poll(&mut self) -> Result<Option<TypedObservation>, String> {
        self.probe.polls[Probe::index(self.family)].fetch_add(1, Ordering::Relaxed);
        if !self.pending {
            return Ok(None);
        }
        self.pending = false;
        Ok(match self.family {
            ReferenceFamily::FundingPolicy => {
                funding_observation(FundingPolicyDisposition::Reported(FundingPolicySample {
                    symbol: "BTCUSDT".to_owned(),
                    adjusted_rate_cap: 0.01,
                    adjusted_rate_floor: -0.01,
                    funding_interval_hours: 8,
                    request_started_us: self.revision,
                    received_at_us: self.revision + 1,
                    source_revision: self.revision,
                    source_fingerprint: self.fingerprint,
                    sampler_generation: self.source_generation,
                    request_sequence: self.revision,
                }))
            }
            ReferenceFamily::ProviderBasis => {
                let period_start_us = self.revision * 300_000_000;
                basis_observation(ProviderBasisResponse {
                    pair: "BTCUSDT".to_owned(),
                    contract_type: "PERPETUAL".to_owned(),
                    period: "5m".to_owned(),
                    index_price: 60_000.0,
                    futures_price: 60_030.0,
                    absolute_basis: 30.0,
                    basis_rate: 0.0005,
                    annualized_basis_rate: Some(0.05256),
                    period_start_us,
                    request_started_us: period_start_us + 1,
                    received_at_us: period_start_us + 300_000_000,
                    source_revision: self.revision,
                    source_fingerprint: self.fingerprint,
                    sampler_generation: self.source_generation,
                    request_sequence: self.revision,
                })
            }
        })
    }

    fn shutdown(&mut self) -> Result<(), String> {
        let index = Probe::index(self.family);
        self.probe.stopping[index].store(true, Ordering::Release);
        if self.probe.stall_stop[index].load(Ordering::Acquire) {
            let released = self.probe.release.0.lock().expect("release lock");
            let _guard = self
                .probe
                .release
                .1
                .wait_while(released, |released| !*released)
                .expect("release wait");
        }
        if !self.stopped {
            self.stopped = true;
            self.probe.stops[index].fetch_add(1, Ordering::AcqRel);
            self.probe.active[index].fetch_sub(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

fn settings(
    port: &SettingsPort,
    funding_poll_us: u64,
    basis_poll_us: u64,
) -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    candidate.observation_policy.funding_policy_poll_us = funding_poll_us;
    candidate.observation_policy.provider_basis_poll_us = basis_poll_us;
    port.apply(candidate).expect("settings")
}

fn plan_with_ingress(
    settings: SharedSettingsSnapshot,
) -> (
    ReferencePlan,
    super::ingress::ObservationIngress,
    super::ingress::ObservationReceiver,
) {
    let (ingress, receiver) = super::ingress::ObservationIngress::bounded(settings.clone());
    (
        ReferencePlan::new(settings, Some(ingress.clone())),
        ingress,
        receiver,
    )
}

fn publish_without_contention(
    supervisor: &ReferenceSourceSupervisor,
    plan: ReferencePlan,
) -> ReferencePlanPublishOutcome {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let outcome = supervisor.try_publish(plan.clone());
        if outcome != ReferencePlanPublishOutcome::Contended {
            return outcome;
        }
        assert!(
            Instant::now() < deadline,
            "reference plan lock stayed contended"
        );
        thread::yield_now();
    }
}

fn wait_for_admission(
    receiver: &mut super::ingress::ObservationReceiver,
    family: ObservationFamily,
    revision: u64,
    started: Instant,
) {
    loop {
        assert!(started.elapsed() < Duration::from_millis(250));
        if let Some(item) = receiver.try_next()
            && item.observation.header.family == family
            && item.observation.header.sample.source.settings_revision == revision
        {
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn stalled_family_keeps_peer_live_and_coalesces_to_the_latest_plan() {
    let probe = Arc::new(Probe::default());
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(ProbeFactory(Arc::clone(&probe))))
        .expect("two lifecycle lanes start");
    let _release_on_failure = ReleaseStopsOnDrop(Arc::clone(&probe));
    let port = SettingsPort::new();
    let initial = settings(&port, 300_000_000, 60_000_000);
    assert_eq!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(initial)),
        ReferencePlanPublishOutcome::Published
    );
    probe.wait_until(
        || {
            probe
                .starts
                .iter()
                .all(|value| value.load(Ordering::Acquire) == 1)
        },
        "both families must start",
    );

    probe.stall_stop[0].store(true, Ordering::Release);
    let second = settings(&port, 301_000_000, 60_000_000);
    assert!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(second)).accepted()
    );
    probe.wait_until(
        || probe.stopping[0].load(Ordering::Acquire),
        "funding stop must reach the injected stall",
    );
    let peer_polls = probe.polls[1].load(Ordering::Acquire);
    let started = Instant::now();
    let third = settings(&port, 302_000_000, 60_000_000);
    let fourth = settings(&port, 303_000_000, 60_000_000);
    assert!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(third)).accepted()
    );
    let (fourth_plan, fourth_ingress, mut fourth_receiver) = plan_with_ingress(fourth.clone());
    assert!(publish_without_contention(&supervisor, fourth_plan).accepted());
    probe.wait_until(
        || probe.applied_revision[1].load(Ordering::Acquire) == fourth.revision(),
        "provider basis must apply the latest plan",
    );
    assert!(started.elapsed() < Duration::from_millis(250));
    wait_for_admission(
        &mut fourth_receiver,
        ObservationFamily::ProviderBasis,
        fourth.revision(),
        started,
    );
    assert!(probe.polls[1].load(Ordering::Acquire) > peer_polls);
    let peer = fourth_ingress
        .snapshot()
        .family(ObservationFamily::ProviderBasis)
        .copied()
        .expect("provider basis ingress");
    assert_eq!((peer.depth, peer.drops, peer.lineage_overflow), (0, 0, 0));
    assert_eq!(probe.starts[1].load(Ordering::Acquire), 1);
    assert_eq!(probe.stops[1].load(Ordering::Acquire), 0);
    assert_eq!(supervisor.test_bounds(), (2, 2, 1));

    probe.release_stops();
    probe.wait_until(
        || probe.applied_revision[0].load(Ordering::Acquire) == fourth.revision(),
        "funding must skip obsolete pending plans",
    );
    assert_eq!(probe.starts[0].load(Ordering::Acquire), 2);
    let stop = supervisor.stop();
    assert_eq!(stop.orphan_lanes, 0);
    assert_eq!(probe.active[0].load(Ordering::Acquire), 0);
    assert_eq!(probe.active[1].load(Ordering::Acquire), 0);
}

#[test]
fn family_local_start_failure_does_not_stop_or_suppress_the_peer() {
    let probe = Arc::new(Probe::default());
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(ProbeFactory(Arc::clone(&probe))))
        .expect("two lifecycle lanes start");
    let port = SettingsPort::new();
    let initial = settings(&port, 300_000_000, 60_000_000);
    assert!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(initial)).accepted()
    );
    probe.wait_until(
        || {
            probe
                .starts
                .iter()
                .all(|value| value.load(Ordering::Acquire) == 1)
        },
        "both families must start",
    );
    probe.fail_start[0].store(true, Ordering::Release);
    let peer_polls = probe.polls[1].load(Ordering::Acquire);
    let changed = settings(&port, 301_000_000, 60_000_000);
    let (changed_plan, _changed_ingress, mut changed_receiver) = plan_with_ingress(changed.clone());
    assert!(publish_without_contention(&supervisor, changed_plan).accepted());
    probe.wait_until(
        || probe.stops[0].load(Ordering::Acquire) == 1,
        "funding replacement must stop its old handle",
    );
    probe.wait_until(
        || probe.applied_revision[1].load(Ordering::Acquire) == changed.revision(),
        "peer provenance must still rotate",
    );
    assert_eq!(probe.starts[1].load(Ordering::Acquire), 1);
    assert_eq!(probe.stops[1].load(Ordering::Acquire), 0);
    assert!(probe.polls[1].load(Ordering::Acquire) > peer_polls);
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_millis(250));
        if let Some(item) = changed_receiver.try_next()
            && item.observation.header.family == ObservationFamily::FundingPolicy
            && let v2_market_observation::ObservationPayload::ReferenceSourceQuality(quality) =
                item.observation.payload
            && quality.reason == v2_market_observation::SampledSourceReason::StartFailed
        {
            assert_eq!(quality.identity.source.source_generation, 2);
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let stop = supervisor.stop();
    assert_eq!(stop.orphan_lanes, 0);
}

#[test]
fn runtime_start_failure_reaches_ingress_with_exact_cause_and_settings_identity() {
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(RuntimeFailureFactory))
        .expect("two lifecycle lanes start");
    let snapshot = settings(&SettingsPort::new(), 300_000_000, 60_000_000);
    let (plan, _ingress, mut receiver) = plan_with_ingress(snapshot.clone());
    assert!(publish_without_contention(&supervisor, plan).accepted());

    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_millis(250));
        if let Some(item) = receiver.try_next()
            && item.observation.header.family == ObservationFamily::FundingPolicy
            && let ObservationPayload::ReferenceSourceQuality(quality) = item.observation.payload
        {
            assert_eq!(quality.state, SampledSourceState::Unavailable);
            assert_eq!(quality.reason, SampledSourceReason::RuntimeStartFailed);
            assert_eq!(quality.identity.source.source_generation, 1);
            assert_eq!(
                quality.identity.source.settings_revision,
                snapshot.revision()
            );
            assert_eq!(
                quality.identity.source.settings_fingerprint,
                snapshot.fingerprint()
            );
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(supervisor.stop().orphan_lanes, 0);
}

#[test]
fn stalled_provider_basis_lane_does_not_delay_funding_policy() {
    let probe = Arc::new(Probe::default());
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(ProbeFactory(Arc::clone(&probe))))
        .expect("two lifecycle lanes start");
    let _release_on_failure = ReleaseStopsOnDrop(Arc::clone(&probe));
    let port = SettingsPort::new();
    let initial = settings(&port, 300_000_000, 60_000_000);
    assert!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(initial)).accepted()
    );
    probe.wait_until(
        || {
            probe
                .starts
                .iter()
                .all(|value| value.load(Ordering::Acquire) == 1)
        },
        "both families must start",
    );

    probe.stall_stop[1].store(true, Ordering::Release);
    let basis_change = ReferencePlan::without_ingress(settings(&port, 300_000_000, 61_000_000));
    assert!(publish_without_contention(&supervisor, basis_change).accepted());
    probe.wait_until(
        || probe.stopping[1].load(Ordering::Acquire),
        "provider basis stop must reach the injected stall",
    );
    let funding_polls = probe.polls[0].load(Ordering::Acquire);
    let started = Instant::now();
    let latest = settings(&port, 300_000_000, 62_000_000);
    let (latest_plan, latest_ingress, mut latest_receiver) = plan_with_ingress(latest.clone());
    assert!(publish_without_contention(&supervisor, latest_plan).accepted());
    probe.wait_until(
        || probe.applied_revision[0].load(Ordering::Acquire) == latest.revision(),
        "funding policy must apply independently",
    );
    assert!(started.elapsed() < Duration::from_millis(250));
    wait_for_admission(
        &mut latest_receiver,
        ObservationFamily::FundingPolicy,
        latest.revision(),
        started,
    );
    assert!(probe.polls[0].load(Ordering::Acquire) > funding_polls);
    let peer = latest_ingress
        .snapshot()
        .family(ObservationFamily::FundingPolicy)
        .copied()
        .expect("funding ingress");
    assert_eq!((peer.depth, peer.drops, peer.lineage_overflow), (0, 0, 0));
    assert_eq!(probe.starts[0].load(Ordering::Acquire), 1);
    assert_eq!(probe.stops[0].load(Ordering::Acquire), 0);

    probe.release_stops();
    probe.wait_until(
        || probe.applied_revision[1].load(Ordering::Acquire) == latest.revision(),
        "provider basis must resume at the latest plan",
    );
    assert_eq!(supervisor.stop().orphan_lanes, 0);
}

#[test]
fn contended_coherent_publication_mutates_neither_lane() {
    let probe = Arc::new(Probe::default());
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(ProbeFactory(probe)))
        .expect("two lifecycle lanes start");
    let initial_settings = settings(&SettingsPort::new(), 300_000_000, 60_000_000);
    let outcome = supervisor.test_with_mailbox_locked(ReferenceFamily::FundingPolicy, || {
        supervisor.try_publish(ReferencePlan::without_ingress(initial_settings))
    });
    assert_eq!(outcome, ReferencePlanPublishOutcome::Contended);
    assert_eq!(supervisor.test_pending_revisions(), (None, None));
    let port = SettingsPort::new();
    let seeded = settings(&port, 301_000_000, 61_000_000);
    let replacement = settings(&port, 302_000_000, 62_000_000);
    let (outcome, retained) = ReferenceSourceSupervisor::test_second_lock_contention(
        ReferencePlan::without_ingress(seeded.clone()),
        ReferencePlan::without_ingress(replacement),
    );
    assert_eq!(outcome, ReferencePlanPublishOutcome::Contended);
    assert_eq!(retained, Some(seeded.revision()));
    assert_eq!(supervisor.stop().orphan_lanes, 0);
}

#[test]
fn stale_inflight_response_is_rejected_after_target_rotation() {
    let probe = Arc::new(StaleProbe::default());
    let supervisor = ReferenceSourceSupervisor::start(Arc::new(StaleFactory(Arc::clone(&probe))))
        .expect("two lifecycle lanes start");
    let port = SettingsPort::new();
    let mut initial_candidate = SettingsCandidate::minimal("BTCUSDT");
    initial_candidate
        .observation_policy
        .funding_policy_sampler_enabled = true;
    let initial = port.apply(initial_candidate).expect("initial settings");
    assert!(
        publish_without_contention(&supervisor, ReferencePlan::without_ingress(initial.clone()))
            .accepted()
    );
    let initial_started = Instant::now();
    while probe.started_revision.load(Ordering::Acquire) != initial.revision() {
        assert!(initial_started.elapsed() < Duration::from_millis(250));
        thread::sleep(Duration::from_millis(1));
    }
    let mut rotated_candidate = initial.candidate().clone();
    rotated_candidate
        .observation_policy
        .funding_policy_stale_after_us += 1;
    let rotated = port.apply(rotated_candidate).expect("rotated settings");
    let (rotated_plan, rotated_ingress, mut rotated_receiver) = plan_with_ingress(rotated.clone());
    assert!(publish_without_contention(&supervisor, rotated_plan).accepted());
    let started = Instant::now();
    while probe.updated_revision.load(Ordering::Acquire) != rotated.revision() {
        assert!(started.elapsed() < Duration::from_millis(250));
        thread::sleep(Duration::from_millis(1));
    }
    probe.release.store(true, Ordering::Release);
    while !probe.polled.load(Ordering::Acquire) {
        assert!(started.elapsed() < Duration::from_millis(250));
        thread::sleep(Duration::from_millis(1));
    }
    assert!(rotated_receiver.try_next().is_none());
    let funding = rotated_ingress
        .snapshot()
        .family(ObservationFamily::FundingPolicy)
        .copied()
        .expect("funding ingress");
    assert_eq!((funding.depth, funding.drops), (0, 0));
    assert_eq!(supervisor.stop().orphan_lanes, 0);
}
