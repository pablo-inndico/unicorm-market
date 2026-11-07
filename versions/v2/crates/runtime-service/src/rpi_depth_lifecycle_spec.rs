use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use v2_market_data_binance::rpi_depth::RpiDepthConfig;
use v2_market_observation::RpiDepthAvailability;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

use crate::observation_pipeline::rpi_depth_supervisor::{
    RpiDepthPlan, RpiDepthPlanChange, RpiDepthPlanMailbox, RpiDepthPlanPublishOutcome,
    RpiDepthSupervisor, RpiDepthTransport, RpiDepthTransportFactory, RpiDepthTransportStatus,
    classify_rpi_depth_plan,
};

fn settings(configure: impl FnMut(&mut SettingsCandidate)) -> SharedSettingsSnapshot {
    let port = SettingsPort::new();
    settings_on(&port, configure)
}

fn settings_on(
    port: &SettingsPort,
    mut configure: impl FnMut(&mut SettingsCandidate),
) -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    configure(&mut candidate);
    port.apply(candidate).expect("settings")
}

fn publish_settings_with_retry(supervisor: &RpiDepthSupervisor, settings: &SharedSettingsSnapshot) {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match supervisor.try_publish(settings.clone()) {
            RpiDepthPlanPublishOutcome::Published | RpiDepthPlanPublishOutcome::Replaced => return,
            RpiDepthPlanPublishOutcome::Contended => {
                assert!(
                    Instant::now() < deadline,
                    "RPI fixture publication stayed contended"
                );
                std::thread::yield_now();
            }
            RpiDepthPlanPublishOutcome::Disconnected => {
                panic!("RPI fixture supervisor disconnected")
            }
        }
    }
}

#[test]
fn plan_classification_separates_provenance_owner_and_transport_changes() {
    let initial = RpiDepthPlan::from_settings(settings(|_| {}));
    let provenance = RpiDepthPlan::from_settings(settings(|value| value.leverage = 2.0));
    let owner = RpiDepthPlan::from_settings(settings(|value| {
        value.stale_after_us = value.stale_after_us.saturating_add(1_000)
    }));
    let transport =
        RpiDepthPlan::from_settings(settings(|value| value.set_pair("ETHUSDT").expect("pair")));
    let disabled = RpiDepthPlan::from_settings(settings(|value| {
        value.observation_policy.rpi_depth_source = false
    }));

    assert_eq!(
        classify_rpi_depth_plan(Some(&initial), &provenance),
        RpiDepthPlanChange::ProvenanceOnly
    );
    assert_eq!(
        classify_rpi_depth_plan(Some(&initial), &owner),
        RpiDepthPlanChange::OwnerPolicy
    );
    assert_eq!(
        classify_rpi_depth_plan(Some(&initial), &transport),
        RpiDepthPlanChange::TransportProjection
    );
    assert_eq!(
        classify_rpi_depth_plan(Some(&initial), &disabled),
        RpiDepthPlanChange::Disable
    );
}

#[test]
fn latest_plan_mailbox_replaces_without_waiting_or_growing() {
    let (sender, mut receiver) = RpiDepthPlanMailbox::channel();
    let first = RpiDepthPlan::from_settings(settings(|_| {}));
    let second = RpiDepthPlan::from_settings(settings(|value| value.leverage = 2.0));
    let started = Instant::now();

    assert_eq!(
        sender.try_publish(first),
        RpiDepthPlanPublishOutcome::Published
    );
    assert_eq!(
        sender.try_publish(second.clone()),
        RpiDepthPlanPublishOutcome::Replaced
    );
    assert!(started.elapsed() < Duration::from_millis(5));
    assert_eq!(
        receiver.try_latest().expect("latest").revision(),
        second.revision()
    );
    assert!(receiver.try_latest().is_none());
    let status = sender.snapshot();
    assert_eq!(status.depth, 0);
    assert_eq!(status.replacements, 1);
    assert_eq!(status.capacity, 1);
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum TransportEvent {
    Started(String, u64),
    Provenance(u64, u64),
    Stopped(String),
}

#[derive(Clone, Default)]
struct ScriptedFactory {
    events: Arc<Mutex<Vec<TransportEvent>>>,
    live_workers: Arc<Mutex<usize>>,
}

struct ScriptedTransport {
    pair: String,
    events: Arc<Mutex<Vec<TransportEvent>>>,
    live_workers: Arc<Mutex<usize>>,
}

impl RpiDepthTransport for ScriptedTransport {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.events
            .lock()
            .expect("events")
            .push(TransportEvent::Provenance(revision, fingerprint));
    }

    fn poll(&self) -> Option<v2_market_data_binance::rpi_depth::RpiDepthPayload> {
        None
    }

    fn stop(&mut self) {
        self.events
            .lock()
            .expect("events")
            .push(TransportEvent::Stopped(self.pair.clone()));
        let mut live = self.live_workers.lock().expect("live workers");
        *live = live.saturating_sub(1);
    }
}

impl RpiDepthTransportFactory for ScriptedFactory {
    fn start(&self, config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        self.events
            .lock()
            .expect("events")
            .push(TransportEvent::Started(
                config.identity.pair.clone(),
                config.identity.source_revision,
            ));
        *self.live_workers.lock().expect("live workers") += 1;
        Ok(Box::new(ScriptedTransport {
            pair: config.identity.pair,
            events: Arc::clone(&self.events),
            live_workers: Arc::clone(&self.live_workers),
        }))
    }
}

struct FailedStatusTransport;

impl RpiDepthTransport for FailedStatusTransport {
    fn update_provenance(&mut self, _revision: u64, _fingerprint: u64) {}

    fn poll(&self) -> Option<v2_market_data_binance::rpi_depth::RpiDepthPayload> {
        None
    }

    fn try_status(&self) -> Option<RpiDepthTransportStatus> {
        Some(RpiDepthTransportStatus {
            generation: 3,
            recoveries: 2,
            failure_reason: Some(Arc::from("RPI DNS failed: no resolver response")),
        })
    }

    fn stop(&mut self) {}
}

struct FailedStatusFactory;

impl RpiDepthTransportFactory for FailedStatusFactory {
    fn start(&self, _config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        Ok(Box::new(FailedStatusTransport))
    }
}

struct StartFailureFactory;

impl RpiDepthTransportFactory for StartFailureFactory {
    fn start(&self, _config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        Err("RPI worker failed to start: thread capacity exhausted".to_owned())
    }
}

#[test]
fn transport_start_failure_is_not_discarded_as_warming() {
    let supervisor = RpiDepthSupervisor::start(Arc::new(StartFailureFactory));
    let applied = settings(|_| {});
    assert!(supervisor.try_publish(applied.clone()).is_admitted());
    assert!(supervisor.wait_for_revision(applied.revision(), Duration::from_secs(1)));

    let deadline = Instant::now() + Duration::from_secs(1);
    let failed = loop {
        if let Some(snapshot) = supervisor.rpi_snapshot()
            && snapshot.quality.availability == RpiDepthAvailability::Unavailable
        {
            break snapshot;
        }
        assert!(Instant::now() < deadline, "start failure was not published");
        std::thread::yield_now();
    };
    assert_eq!(
        failed.transport_failure_reason.as_deref(),
        Some("RPI worker failed to start: thread capacity exhausted")
    );
    supervisor.stop();
}

#[test]
fn permanent_transport_failure_becomes_unavailable_with_exact_runtime_reason() {
    let supervisor = RpiDepthSupervisor::start(Arc::new(FailedStatusFactory));
    let applied = settings(|_| {});
    assert!(supervisor.try_publish(applied.clone()).is_admitted());
    assert!(supervisor.wait_for_revision(applied.revision(), Duration::from_secs(1)));

    let deadline = Instant::now() + Duration::from_secs(1);
    let failed = loop {
        if let Some(snapshot) = supervisor.rpi_snapshot()
            && snapshot.quality.availability == RpiDepthAvailability::Unavailable
        {
            break snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "transport failure was not published"
        );
        std::thread::yield_now();
    };

    assert_eq!(failed.quality.source_generation, 3);
    assert_eq!(failed.quality.recovery_count, 2);
    assert_eq!(
        failed.transport_failure_reason.as_deref(),
        Some("RPI DNS failed: no resolver response")
    );
    let stopped = supervisor.stop();
    assert!(stopped.elapsed < Duration::from_millis(1_500));
    assert_eq!(stopped.orphan_workers, 0);
}

#[test]
fn provenance_rotation_does_not_restart_but_transport_replacement_is_asynchronous() {
    let factory = ScriptedFactory::default();
    let supervisor = RpiDepthSupervisor::start(Arc::new(factory.clone()));
    let port = SettingsPort::new();
    let first = settings_on(&port, |_| {});
    let provenance = settings_on(&port, |value| value.leverage = 2.0);
    let replacement = settings_on(&port, |value| value.set_pair("ETHUSDT").expect("pair"));

    publish_settings_with_retry(&supervisor, &first);
    assert!(supervisor.wait_for_revision(first.revision(), Duration::from_secs(1)));
    let warming_deadline = Instant::now() + Duration::from_secs(1);
    while supervisor.rpi_snapshot().is_none() && Instant::now() < warming_deadline {
        std::thread::yield_now();
    }
    assert_eq!(
        supervisor
            .rpi_snapshot()
            .expect("RPI state")
            .quality
            .availability,
        RpiDepthAvailability::Warming
    );
    publish_settings_with_retry(&supervisor, &provenance);
    assert!(supervisor.wait_for_revision(provenance.revision(), Duration::from_secs(1)));
    publish_settings_with_retry(&supervisor, &replacement);
    assert!(supervisor.wait_for_revision(replacement.revision(), Duration::from_secs(1)));

    let events = factory.events.lock().expect("events").clone();
    assert_eq!(
        events[0],
        TransportEvent::Started("BTCUSDT".to_owned(), first.revision())
    );
    assert!(events.contains(&TransportEvent::Provenance(
        provenance.revision(),
        provenance.fingerprint()
    )));
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, TransportEvent::Started(_, _)))
            .count(),
        2
    );
    assert!(events.contains(&TransportEvent::Stopped("BTCUSDT".to_owned())));

    let stopped = supervisor.stop();
    assert!(stopped.elapsed < Duration::from_millis(1_500));
    assert_eq!(stopped.orphan_workers, 0);
    assert_eq!(*factory.live_workers.lock().expect("live workers"), 0);
}

#[test]
fn disabling_or_stopping_supervisor_cancels_and_joins_the_owned_worker() {
    let factory = ScriptedFactory::default();
    let supervisor = RpiDepthSupervisor::start(Arc::new(factory.clone()));
    let port = SettingsPort::new();
    let enabled = settings_on(&port, |_| {});
    let disabled = settings_on(&port, |value| {
        value.observation_policy.rpi_depth_source = false
    });
    supervisor.try_publish(enabled.clone());
    assert!(supervisor.wait_for_revision(enabled.revision(), Duration::from_secs(1)));
    supervisor.try_publish(disabled.clone());
    assert!(supervisor.wait_for_revision(disabled.revision(), Duration::from_secs(1)));
    assert_eq!(*factory.live_workers.lock().expect("live workers"), 0);

    let stopped = supervisor.stop();
    assert!(stopped.elapsed < Duration::from_millis(1_500));
    assert_eq!(stopped.orphan_workers, 0);
}
