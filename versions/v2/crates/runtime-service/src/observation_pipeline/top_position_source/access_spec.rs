use super::*;
#[test]
fn invalid_rotation_cannot_manufacture_an_original_access_refusal() {
    let (_, s) = settings(8);
    let factory = FakeFactory::default();
    let auth = Arc::new(CaptureAuthority::default());
    let access = Arc::new(access::AccessState::default());
    let mut c = Controller::with_clock(
        Arc::new(factory.clone()),
        auth.clone(),
        Arc::new(AssessmentClock::default()),
        access.clone(),
    );
    let (i, _rx) = ObservationIngress::bounded(s.clone());
    c.update_target(TopPositionPlan::new(s, auth.observe(true), Some(i)));
    c.tick(1000);
    let request = factory.emit(1100, 4.0).unwrap();
    let custody = c.custody();
    custody.request_failed(
        request,
        TopTraderPositionRequestFailure::AccessRejected {
            rotation_generation: 99,
        },
    );
    assert!(access.snapshot().1.is_none());
    assert!(!access.snapshot().0);
    assert!(
        custody.health().unwrap().fail_closed,
        "foreign rotation was accepted as a valid terminal notice"
    );
    assert!(!c.stop().complete);
}
#[test]
fn callback_during_source_shutdown_cannot_start_a_replacement_with_the_rejected_capability() {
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
    let original = factory.prepare_inflight();
    let mut candidate = s.candidate().clone();
    candidate
        .observation_policy
        .top_trader_position_ratio_poll_us = 600_000_000;
    candidate
        .observation_policy
        .top_trader_position_ratio_stale_after_us = 900_000_000;
    let next = port.apply(candidate).unwrap();
    let (i, _rx) = ObservationIngress::bounded(next.clone());
    c.update_target(TopPositionPlan::new(next, auth.token(), Some(i)));
    c.tick(1100);
    c.tick(1101);
    assert!(access.snapshot().0);
    let origin = access
        .snapshot()
        .1
        .expect("retirement discarded original access provenance");
    assert_eq!(
        origin.header.sample.source.settings_revision,
        original.source_revision
    );
    assert_eq!(
        origin.details.request_sequence,
        Some(original.request_sequence)
    );
    assert_eq!(
        factory.counters().0,
        1,
        "replacement started after retirement callback rejected the same key"
    );
    assert!(c.stop().complete);
}

#[test]
fn contended_rejection_callback_stays_blocked_with_explicit_unknown_provenance() {
    let (_, s) = settings(8);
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
    c.update_target(TopPositionPlan::new(s, auth.observe(true), Some(i.clone())));
    c.tick(1000);
    drain(&mut rx);
    let req = factory.prepare_inflight();
    factory.state.lock().unwrap().inflight = None;
    let custody = c.custody();
    let guard = custody.state.lock().unwrap();
    custody.request_failed(
        req,
        TopTraderPositionRequestFailure::AccessRejected {
            rotation_generation: 7,
        },
    );
    assert!(access.snapshot().0);
    assert!(access.snapshot().1.is_none());
    drop(guard);
    c.tick(1100);
    let rows = drain(&mut rx);
    assert!(rows.iter().any(|x|matches!(x.observation.payload,P::TopTraderPositionQuality(q) if q.kind==K::UnknownLineage &&q.unknown_lineage_overflows>0)));
    assert!(i.snapshot().family(F::ExecutedTrade).unwrap().authoritative);
    assert!(!c.stop().complete);
}
