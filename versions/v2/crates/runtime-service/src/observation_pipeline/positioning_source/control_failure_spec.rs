//! Real controller stop characterization; no file, socket, thread or provider I/O.
use super::super::{
    Error, GlobalAccountOutputRefusal, GlobalAccountRequestCustody, Response,
    controller::Controller,
    controller_fixture::{self as fixture, FakeFactory},
    factory::{GlobalSampler, GlobalSamplerFactory, StartFailure},
    retirement::Disposition,
};
use super::*;
use crate::observation_pipeline::ingress::{ObservationIngress, ObservationReceiver};
use v2_market_data_binance::SampledWorkerStatus;

fn setup(
    factory: Arc<dyn GlobalSamplerFactory>,
    fake: &FakeFactory,
) -> (Controller, SharedSettingsSnapshot, ObservationReceiver) {
    let (_, settings) = fixture::settings(4);
    let authority = Arc::new(CaptureAuthority::default());
    let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
    let plan = PositioningPlan::new(settings.clone(), authority.observe(true), Some(ingress));
    let mut controller = Controller::new(factory, authority);
    controller.update_target(plan);
    controller.tick(1_000);
    let state = fake.state.lock().unwrap();
    assert_eq!(state.starts, 1);
    assert!(Arc::ptr_eq(
        &state.latest.as_ref().unwrap().settings,
        &settings,
    ));
    (controller, settings, receiver)
}

#[test]
fn stop_with_custody_held_returns_incomplete_and_never_recovers_false_completeness() {
    let fake = FakeFactory::default();
    let (mut controller, settings, _receiver) = setup(Arc::new(fake.clone()), &fake);
    let request = fake.emit(1_100, 2.0).unwrap();
    let custody = controller.custody();
    let held = custody.state.lock().unwrap();
    assert!(Arc::ptr_eq(&held.current, &settings));

    // Holding this lock on the caller proves stop cannot wait for its release.
    let stopped = controller.stop();
    assert!(stopped.classified);
    assert!(!stopped.complete);
    assert!(!stopped.shutdown_failed);
    assert!(stopped.unknown_incidents > 0);
    assert_eq!(stopped.generation, request.sampler_generation);
    assert!(matches!(custody.bind(request), Err(Error::Retired)));
    assert_eq!(fake.counters().1, 1);

    drop(held);
    let after_release = controller.stop();
    assert_eq!(
        after_release, stopped,
        "unlocking cannot certify missing lineage"
    );
    let health = custody.health().unwrap();
    assert!(health.retired && health.fail_closed);
    assert_eq!(fake.counters().0, 1, "stop cannot restart the sampler");
    assert_eq!(fake.counters().1, 1, "retirement must not repeat shutdown");
}

struct FailingShutdownFactory(FakeFactory);
struct FailingShutdownSampler(Box<dyn GlobalSampler>);
impl GlobalSamplerFactory for FailingShutdownFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        self.0
            .start(settings, generation, custody)
            .map(|inner| Box::new(FailingShutdownSampler(inner)) as Box<dyn GlobalSampler>)
    }
}
impl GlobalSampler for FailingShutdownSampler {
    fn poll(&mut self) -> Result<Option<Response>, ()> {
        self.0.poll()
    }
    fn status(&self) -> SampledWorkerStatus {
        self.0.status()
    }
    fn shutdown(&mut self) -> Result<(), ()> {
        self.0.shutdown()?;
        Err(())
    }
}

#[test]
fn sampler_shutdown_error_is_sticky_and_preserves_the_exact_known_request() {
    let fake = FakeFactory::default();
    let factory = Arc::new(FailingShutdownFactory(fake.clone()));
    let (mut controller, _settings, _receiver) = setup(factory, &fake);
    let request = fake.emit(1_100, 2.0).unwrap();
    let custody = controller.custody();

    let stopped = controller.stop();
    assert!(stopped.classified && stopped.shutdown_failed);
    assert!(
        !stopped.complete,
        "a port shutdown error cannot certify closure"
    );
    assert_eq!(stopped.known, 1);
    assert_eq!(stopped.unknown_incidents, 0);
    let entries = controller.ledger().entries().collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].request, request);
    assert_eq!(
        entries[0].disposition,
        Disposition::Refused(GlobalAccountOutputRefusal::ShutdownRetired),
    );
    assert_eq!(entries[0].request_started_us, Some(1_099));
    assert_eq!(entries[0].received_at_us, Some(1_100));
    assert_eq!(entries[0].period_end_us, Some(1_090));
    assert!(matches!(custody.bind(request), Err(Error::Retired)));
    assert_eq!(controller.stop(), stopped);
    assert_eq!(
        fake.counters().0,
        1,
        "no replacement source after terminal stop"
    );
    assert_eq!(
        fake.counters().1,
        1,
        "a repeated stop keeps the first failure"
    );
}
