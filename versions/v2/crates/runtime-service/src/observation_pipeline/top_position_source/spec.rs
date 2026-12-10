//! F3 source/custody oracles, pure memory; synthetic sampler never starts a thread.
use super::{
    control::{AssessmentClock, CaptureAuthority, TopPositionPlan},
    controller::Controller,
    fixture::{FakeFactory, settings},
    *,
};
use crate::observation_pipeline::ingress::ObservationIngress;
use v2_market_observation::{
    ObservationFamily as F, ObservationPayload as P,
    positioning::top_position::quality::TopTraderPositionQualityKind as K,
};
fn drain(
    rx: &mut crate::observation_pipeline::ingress::ObservationReceiver,
) -> Vec<crate::observation_pipeline::mapper::ObservationWorkItem> {
    std::iter::from_fn(|| rx.try_next()).collect()
}
#[test]
fn f3_preserving_full_retains_one_fact_without_online_loss_or_peer_poisoning() {
    let (_, s) = settings(1);
    let factory = FakeFactory::default();
    let auth = Arc::new(CaptureAuthority::default());
    let (mut c, ingress, mut rx) = {
        let (i, rx) = ObservationIngress::bounded(s.clone());
        (
            Controller::new(Arc::new(factory.clone()), auth.clone()),
            i,
            rx,
        )
    };
    c.update_target(TopPositionPlan::new(
        s,
        auth.observe(true),
        Some(ingress.clone()),
    ));
    c.tick(1000);
    factory.emit(1100, 4.0).unwrap();
    c.tick(1101);
    assert!(
        drain(&mut rx)
            .iter()
            .all(|x| !matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
    );
    c.tick(1102);
    let rows = drain(&mut rx);
    assert_eq!(
        rows.iter()
            .filter(|x| matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
            .count(),
        1,
        "retained F3 output was lost"
    );
    let health = ingress.snapshot();
    assert_eq!(health.family(F::TopTraderPositionRatio).unwrap().drops, 0);
    assert!(health.family(F::ExecutedTrade).unwrap().authoritative);
    assert!(c.stop().complete);
}
#[test]
fn f3_identity_only_rotation_keeps_transport_and_never_restamps_old_output() {
    let (port, s) = settings(4);
    let factory = FakeFactory::default();
    let auth = Arc::new(CaptureAuthority::default());
    let mut c = Controller::new(Arc::new(factory.clone()), auth.clone());
    let (i, mut old) = ObservationIngress::bounded(s.clone());
    c.update_target(TopPositionPlan::new(s.clone(), auth.observe(true), Some(i)));
    c.tick(1000);
    drain(&mut old);
    factory.emit(1100, 2.0).unwrap();
    let mut candidate = s.candidate().clone();
    candidate.leverage = 2.0;
    let next = port.apply(candidate).unwrap();
    let (i, mut rx) = ObservationIngress::bounded(next.clone());
    c.update_target(TopPositionPlan::new(next.clone(), auth.token(), Some(i)));
    c.tick(1101);
    assert!(
        drain(&mut rx)
            .iter()
            .all(|x| !matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
    );
    factory.emit(1200, 4.0).unwrap();
    c.tick(1201);
    let value = drain(&mut rx)
        .into_iter()
        .find(|x| matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
        .expect("new authority not delivered");
    assert!(Arc::ptr_eq(&value.settings, &next));
    assert_eq!(factory.counters().0, 1);
    assert!(c.stop().complete);
}
#[test]
fn rejected_capability_survives_settings_capture_and_io_restart_without_relabeling_origin() {
    let (port, s) = settings(8);
    let factory = FakeFactory::default();
    let auth = Arc::new(CaptureAuthority::default());
    let access = Arc::new(access::AccessState::default());
    let mut c = Controller::with_clock(
        Arc::new(factory.clone()),
        auth.clone(),
        Arc::new(AssessmentClock::default()),
        access.clone(),
    );
    let (i, mut rx) = ObservationIngress::bounded(s.clone());
    c.update_target(TopPositionPlan::new(s.clone(), auth.observe(true), Some(i)));
    c.tick(1000);
    drain(&mut rx);
    factory.emit(1100, 4.0).unwrap();
    factory.reject_access();
    c.tick(1101);
    let rejection=drain(&mut rx).into_iter().find(|x|matches!(x.observation.payload,P::TopTraderPositionQuality(q) if q.kind==K::AccessRejected)).expect("original rejection missing");
    c.tick(1102);
    assert!(
        drain(&mut rx)
            .iter()
            .all(|x| !matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
    );
    let (blocked, origin) = access.snapshot();
    assert!(blocked);
    assert_eq!(origin.unwrap().header, rejection.observation.header);
    for (capture, io) in [(true, false), (false, false), (true, true)] {
        let mut candidate = port.accepted_snapshot().unwrap().candidate().clone();
        candidate.leverage += 1.0;
        if io {
            candidate
                .observation_policy
                .top_trader_position_ratio_poll_us = 600_000_000;
            candidate
                .observation_policy
                .top_trader_position_ratio_stale_after_us = 900_000_000;
        }
        let next = port.apply(candidate).unwrap();
        let (i, mut rx) = ObservationIngress::bounded(next.clone());
        c.update_target(TopPositionPlan::new(
            next.clone(),
            auth.observe(capture),
            Some(i),
        ));
        c.tick(1200);
        let rows = drain(&mut rx);
        assert!(
            rows.iter()
                .all(|x| !matches!(x.observation.payload, P::TopTraderPositionRatioDetails(_)))
        );
        assert!(rows.iter().any(|x|Arc::ptr_eq(&x.settings,&next)&&matches!(x.observation.payload,P::TopTraderPositionQuality(q) if q.kind==K::Stopped)),"current authority lacks truthful stopped assessment");
        assert_eq!(access.snapshot().1, origin);
    }
    assert_eq!(
        factory.counters().0,
        1,
        "same rejected capability restarted"
    );
    assert!(c.stop().complete);
}

#[test]
fn rejected_callback_blocks_before_settings_can_supersede_its_original_notice() {
    let (port, s) = settings(8);
    let factory = FakeFactory::default();
    let auth = Arc::new(CaptureAuthority::default());
    let access = Arc::new(access::AccessState::default());
    let mut c = Controller::with_clock(
        Arc::new(factory.clone()),
        auth.clone(),
        Arc::new(AssessmentClock::default()),
        access.clone(),
    );
    let (i, mut first) = ObservationIngress::bounded(s.clone());
    c.update_target(TopPositionPlan::new(s.clone(), auth.observe(true), Some(i)));
    c.tick(1000);
    drain(&mut first);
    factory.reject_access();
    assert!(
        access.snapshot().0,
        "rejection must block at callback, before a later Settings plan"
    );
    let mut candidate = s.candidate().clone();
    candidate.leverage += 1.0;
    let next = port.apply(candidate).unwrap();
    let (i, mut rx) = ObservationIngress::bounded(next.clone());
    c.update_target(TopPositionPlan::new(next.clone(), auth.token(), Some(i)));
    for at in 1100..1105 {
        c.tick(at);
    }
    let (blocked, origin) = access.snapshot();
    assert!(blocked);
    let origin = origin.expect("superseded request lost original access provenance");
    assert_eq!(origin.header.sample.source.settings_revision, s.revision());
    assert_eq!(
        origin.header.sample.source.settings_fingerprint,
        s.fingerprint()
    );
    assert_eq!(origin.details.request_sequence, Some(1));
    assert!(drain(&mut rx).iter().all(|i|i.observation.header.sample.source.settings_revision==next.revision() && !matches!(i.observation.payload,P::TopTraderPositionQuality(q) if q.kind==K::AccessRejected)));
    assert_eq!(factory.counters().0, 1);
    assert!(c.stop().complete);
}

#[path = "access_spec.rs"]
mod access_spec;
