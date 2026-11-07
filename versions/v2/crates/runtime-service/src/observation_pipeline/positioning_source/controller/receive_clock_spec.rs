//! Controlled receive/assessment clocks; no worker, socket, files or real waits.
use super::super::super::{
    control::{CaptureAuthority, PositioningPlan},
    controller_fixture::{FakeFactory, settings},
};
use super::*;
use crate::observation_pipeline::ingress::{ObservationIngress, ObservationReceiver};
use v2_market_observation::{
    ObservationPayload as P, positioning::quality::GlobalAccountQualityKind as K,
};
struct Fixture {
    controller: Controller,
    factory: FakeFactory,
    authority: Arc<CaptureAuthority>,
    settings: SharedSettingsSnapshot,
    ingress: ObservationIngress,
    receiver: ObservationReceiver,
}
impl Fixture {
    fn new(drain_start: bool) -> Self {
        let (_, settings) = settings(1);
        let factory = FakeFactory::default();
        let authority = Arc::new(CaptureAuthority::default());
        let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
        let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
        controller.update_target(PositioningPlan::new(
            settings.clone(),
            authority.observe(true),
            Some(ingress.clone()),
        ));
        controller.tick(1000);
        if drain_start {
            assert!(receiver.try_next().is_some());
        }
        Self {
            controller,
            factory,
            authority,
            settings,
            ingress,
            receiver,
        }
    }
    fn tick(&mut self, captured: u64, after: u64) {
        let mut first = true;
        self.controller.tick_with_clock(|| {
            if std::mem::take(&mut first) {
                captured
            } else {
                after
            }
        });
    }
    fn healthy(&self) {
        let h = self.controller.custody().health().unwrap();
        assert!(
            !h.fail_closed,
            "a receive newer than the entry clock must not poison custody"
        );
        assert_eq!((h.unknown_lineage_overflows, h.bindings), (0, 0));
    }
}
#[test]
fn reported_response_uses_post_dequeue_clock_without_clamping_or_duplicate_delivery() {
    let mut f = Fixture::new(true);
    let request = f.factory.emit(1100, 2.0).unwrap();
    f.tick(1099, 1101);
    f.healthy();
    let item = f
        .receiver
        .try_next()
        .expect("missing post-dequeue response");
    assert!(Arc::ptr_eq(&item.settings, &f.settings));
    assert_eq!(item.observation.header.sample.receive_time_us, 1100);
    let P::GlobalAccountRatioDetails(v) = item.observation.payload else {
        panic!("expected fact")
    };
    assert_eq!(
        (v.request_sequence, v.request_started_us, v.period_end_us),
        (request.request_sequence, 1099, 1090)
    );
    assert!(f.receiver.try_next().is_none());
    assert!(f.controller.stop().complete);
}
#[test]
fn empty_response_keeps_original_receive_and_a_genuine_later_assessment() {
    let mut f = Fixture::new(true);
    let request = f.factory.emit(1100, 2.0).unwrap();
    *f.factory.state.lock().unwrap().outputs.back_mut().unwrap() = Response::NotReported {
        request,
        request_started_us: 1099,
        received_at_us: 1100,
    };
    f.tick(1099, 1101);
    f.healthy();
    let P::GlobalAccountQuality(q) = f.receiver.try_next().unwrap().observation.payload else {
        panic!("expected not-reported quality")
    };
    assert_eq!(q.kind, K::ProviderNotReported);
    assert_eq!(
        (q.assessed_at_us, q.received_at_us, q.request_sequence),
        (1101, Some(1100), Some(1))
    );
    assert!(f.controller.stop().complete);
}
#[test]
fn refused_notice_is_assessed_after_acquisition_with_original_clocks() {
    let mut f = Fixture::new(true);
    f.factory.emit(1100, 2.0).unwrap();
    let response = f.factory.state.lock().unwrap().outputs.pop_front().unwrap();
    f.controller
        .custody()
        .output_refused(response, GlobalAccountOutputRefusal::Full);
    f.tick(1099, 1101);
    f.healthy();
    let P::GlobalAccountQuality(q) = f.receiver.try_next().unwrap().observation.payload else {
        panic!("expected refused quality")
    };
    assert_eq!(q.kind, K::OutputSaturated);
    assert_eq!(
        (q.assessed_at_us, q.request_started_us, q.received_at_us),
        (1101, Some(1099), Some(1100))
    );
    assert!(f.controller.stop().complete);
}
#[test]
fn legacy_constant_clock_keeps_the_immediate_delivery_path() {
    let mut f = Fixture::new(true);
    f.factory.emit(1100, 2.0).unwrap();
    f.controller.tick(1101);
    f.healthy();
    assert!(matches!(
        f.receiver.try_next().unwrap().observation.payload,
        P::GlobalAccountRatioDetails(_)
    ));
    assert_eq!(f.controller.pending_count(), 0);
    assert!(f.controller.stop().complete);
}
#[test]
fn truly_future_receive_is_fail_closed_and_retirement_retains_the_original() {
    let mut f = Fixture::new(true);
    let request = f.factory.emit(1200, 2.0).unwrap();
    f.tick(1099, 1101);
    assert!(f.receiver.try_next().is_none());
    assert!(f.controller.custody().health().unwrap().fail_closed);
    assert_eq!(
        f.controller.pending_count(),
        1,
        "invalid raw ownership must survive normalization refusal"
    );
    let summary = f.controller.stop();
    assert!(!summary.complete && summary.unknown_incidents > 0);
    let entry = f
        .controller
        .ledger()
        .entries()
        .find(|e| e.request == request)
        .unwrap();
    assert_eq!(
        (
            entry.request_started_us,
            entry.received_at_us,
            entry.period_end_us
        ),
        (Some(1199), Some(1200), Some(1190))
    );
}
#[test]
fn stop_retires_a_preserving_full_response_with_its_original_clock_identity() {
    let mut f = Fixture::new(false);
    let request = f.factory.emit(1100, 2.0).unwrap();
    f.tick(1101, 1102);
    assert_eq!(f.controller.pending_count(), 1);
    f.controller.update_target(PositioningPlan::new(
        f.settings.clone(),
        f.authority.observe(false),
        Some(f.ingress.clone()),
    ));
    f.controller.tick(1103);
    assert!(f.controller.stop().complete);
    let entry = f
        .controller
        .ledger()
        .entries()
        .find(|e| e.request == request)
        .unwrap();
    assert_eq!(
        entry.disposition,
        Disposition::Refused(GlobalAccountOutputRefusal::ShutdownRetired)
    );
    assert_eq!(
        (entry.request_started_us, entry.received_at_us),
        (Some(1099), Some(1100))
    );
}
