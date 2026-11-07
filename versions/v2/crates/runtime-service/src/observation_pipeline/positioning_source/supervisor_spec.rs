//! F1 publication and actual lifecycle integration; recording remains OFF.
use super::controller_fixture::fact;
use super::*;
use crate::observation_pipeline::{
    family_state::initial_families,
    ingress::ObservationIngress,
    mapper,
    positioning_owner::{PositioningOwner, apply_publication},
};
use v2_market_observation::{
    LimitationCode as L, ObservationAvailability as A, ObservationFamily as F,
    positioning::quality::GlobalAccountQualityKind as K,
};
#[test]
fn queued_new_generation_revokes_previous_values_until_owner_consumes_it() {
    let (_, s) = controller_fixture::settings(4);
    let mut owner = PositioningOwner::new(&s);
    let mut families = initial_families(&s);
    let index = usize::from(F::GlobalAccountRatio.code() - 1);
    let original = fact(&s, 3, 110);
    owner
        .apply(
            &mapper::direct_work_item(original, &s).unwrap(),
            110,
            &mut families,
        )
        .unwrap();
    let mut snapshot = owner.snapshot(110);
    assert_eq!(snapshot.unwrap().availability, A::Authoritative);
    let (ingress, mut rx) = ObservationIngress::bounded(s.clone());
    let starting = mapping::simple(&s, 4, 1, 120, K::Starting, 0).unwrap();
    ingress
        .try_publish_positioning(mapper::direct_work_item(starting, &s).unwrap())
        .unwrap();
    let telemetry = ingress.snapshot();
    apply_publication(
        &mut snapshot,
        &mut families[index],
        telemetry.family(F::GlobalAccountRatio).unwrap(),
    );
    assert_eq!(snapshot.unwrap().availability, A::Warming);
    assert_eq!(families[index].availability, A::Warming);
    assert!(snapshot.unwrap().limitations.contains(L::SourceUnavailable));
    assert_eq!(snapshot.unwrap().latest.unwrap().header, original.header);
    assert_eq!(snapshot.unwrap().source_generation, 3);
    let item = rx.try_next().unwrap();
    owner.apply(&item, 120, &mut families).unwrap();
    owner
        .apply(
            &mapper::direct_work_item(fact(&s, 4, 130), &s).unwrap(),
            130,
            &mut families,
        )
        .unwrap();
    assert_eq!(owner.snapshot(130).unwrap().availability, A::Unavailable);
    let status = v2_market_data_binance::SampledWorkerStatus {
        family: "global-account-ratio",
        state: v2_market_data_binance::SampledWorkerState::Healthy,
        reason: v2_market_data_binance::SampledWorkerReason::None,
        source_revision: s.revision(),
        source_fingerprint: s.fingerprint(),
        sampler_generation: 4,
        request_sequence: 1,
        requests: 1,
        provider_weight: 0,
        rate_limits: 0,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        unavailable_reason: None,
    };
    owner
        .apply(
            &mapper::direct_work_item(mapping::status(&status, &s, 2, 131).unwrap(), &s).unwrap(),
            131,
            &mut families,
        )
        .unwrap();
    let mut snapshot = owner.snapshot(131);
    apply_publication(
        &mut snapshot,
        &mut families[index],
        telemetry.family(F::GlobalAccountRatio).unwrap(),
    );
    assert_eq!(snapshot.unwrap().availability, A::Authoritative);
    assert_eq!(snapshot.unwrap().source_generation, 4);
}

#[test]
fn absent_lane_failure_continues_the_last_assessment_without_a_source() {
    let (_, settings) = controller_fixture::settings(4);
    let supervisor = supervisor::PositioningSupervisor::without_lane();
    supervisor.observe(true);
    for generation in 1..=7 {
        assert_eq!(supervisor.shared.clock.advance(), Some(generation));
    }
    for ordinal in 1..=100 {
        assert_eq!(supervisor.shared.clock.next(), Some(ordinal));
    }
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    assert!(supervisor.publish(settings.clone(), Some(ingress.clone())));
    let item = receiver.try_next().expect("explicit unavailable quality");
    let v2_market_observation::ObservationPayload::GlobalAccountQuality(q) =
        item.observation.payload
    else {
        panic!("value-free failure required")
    };
    assert_eq!(item.observation.header.sample.source.source_generation, 7);
    assert_eq!(q.assessment_sequence, 101);
    assert_eq!(q.kind, K::RuntimeStartFailed);
    assert!(Arc::ptr_eq(&item.settings, &settings));
    supervisor.publish(settings, Some(ingress));
    assert!(receiver.try_next().is_none(), "no duplicate fallback");
}

mod native {
    use super::*;
    use crate::{EvidencePipeline, OperatorProjection, RuntimeState, execute_operator_command};
    use std::time::{Duration, Instant};
    use v2_runtime_core::{FileSettingsRepository, OperatorCommand as C, SessionRuntime};
    fn until(mut ready: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(2);
        while !ready() {
            assert!(Instant::now() < end, "owned F1 fixture deadline");
            std::thread::yield_now();
        }
    }
    #[test]
    fn actual_capture_command_keeps_off_on_epoch_under_install_contention() {
        let (port, s) = controller_fixture::settings(4);
        let state = Arc::new(Mutex::new(RuntimeState {
            runtime: SessionRuntime::new(port.clone(), 8),
            settings: port,
            staged: s.candidate().clone(),
            repository: FileSettingsRepository::new(
                std::env::temp_dir().join("unused-f1-settings"),
            ),
            status: String::new(),
            market_status: None,
            futures_market_status: None,
            spot_status: None,
            open_interest_status: None,
            market_enabled: true,
        }));
        let p = crate::observation_pipeline::ObservationPipeline::with_positioning_factory(
            Arc::new(controller_fixture::FakeFactory::default()),
        );
        let projection = OperatorProjection::start();
        let evidence = EvidencePipeline::start(8);
        p.observe_capture(true);
        let authority = &p.positioning_supervisor.authority;
        let old = authority.token();
        let held = p.active.read().unwrap();
        execute_operator_command(&state, C::ToggleMarketData, &projection, &evidence, &p).unwrap();
        execute_operator_command(&state, C::ToggleMarketData, &projection, &evidence, &p).unwrap();
        assert!(
            !authority.matches(old),
            "both actual commands must be observed before a worker turn"
        );
        assert!(state.lock().unwrap().market_enabled);
        let custody = Arc::new(PositioningCustody::new(s, 3).unwrap());
        let port = factory::CaptureCustody {
            inner: custody,
            authority: authority.clone(),
            epoch: old,
            gate: Default::default(),
        };
        assert!(
            port.bind(fixture::request(1)).is_err(),
            "revoked epoch cannot bind I/O"
        );
        drop(held);
        execute_operator_command(&state, C::Open, &projection, &evidence, &p).unwrap();
        let before = authority.token();
        assert!(
            execute_operator_command(&state, C::ToggleMarketData, &projection, &evidence, &p)
                .is_err()
        );
        assert_eq!(authority.token(), before);
    }
    #[test]
    fn actual_pipeline_delivers_fake_fact_and_stops_without_recording() {
        let (_, s) = controller_fixture::settings(4);
        let f = controller_fixture::FakeFactory::default();
        let p = crate::observation_pipeline::ObservationPipeline::with_positioning_factory(
            Arc::new(f.clone()),
        );
        until(|| p.apply_settings(s.clone()) && p.ordinary_ready_for_test(&s));
        let joined = p.active_owner_joined_for_test();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            p.observe_capture(true);
            until(|| p.maintain_positioning(s.clone()));
            until(|| f.counters().0 == 1);
            let request = f.emit(crate::now_us(), 2.5).unwrap();
            until(|| {
                p.cache.try_snapshot().is_some_and(|snap| {
                    snap.global_account
                        .is_some_and(|g| g.availability == A::Authoritative && g.latest.is_some())
                })
            });
            let snapshot = p.cache.try_snapshot().unwrap();
            let global = snapshot.global_account.unwrap();
            assert_eq!(
                global
                    .latest
                    .unwrap()
                    .header
                    .sample
                    .source
                    .settings_revision,
                request.source_revision
            );
            assert_eq!(global.latest.unwrap().details.long_short_ratio, 2.5);
            assert!(Arc::ptr_eq(
                &f.state.lock().unwrap().latest.as_ref().unwrap().settings,
                &s
            ));
            p.observe_capture(false);
            until(|| f.counters().1 == 1);
            until(|| {
                p.cache.try_snapshot().is_some_and(|snap| {
                    snap.global_account
                        .is_some_and(|g| g.availability != A::Authoritative)
                })
            });
        }));
        let stop = p.positioning_supervisor.stop();
        drop(p);
        until(joined);
        result.unwrap();
        assert!(stop.complete, "owned source retirement: {stop:?}");
    }
}

#[test]
fn copied_old_delivery_plan_cannot_retire_a_shared_identity_only_io_gate() {
    use super::{
        control::{CaptureAuthority, PositioningPlan},
        controller::Controller,
    };
    let (port, first) = controller_fixture::settings(4);
    let authority = Arc::new(CaptureAuthority::default());
    let factory = controller_fixture::FakeFactory::default();
    let (a, _rx) = ObservationIngress::bounded(first.clone());
    let old = PositioningPlan::new(first.clone(), authority.observe(true), Some(a));
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    controller.update_target(old.clone());
    controller.tick(1000);
    let mut candidate = first.candidate().clone();
    candidate.leverage = 3.0;
    let next = port.apply(candidate).unwrap();
    let (b, _rx) = ObservationIngress::bounded(next.clone());
    let mut replacement = PositioningPlan::new(next.clone(), authority.token(), Some(b));
    replacement.io_gate = old.io_gate.clone();
    old.data_gate.close(); // Root published AFTER the lane copied the old plan.
    controller.tick(1001);
    assert_eq!(
        factory.counters().1,
        0,
        "delivery revocation is not I/O revocation"
    );
    assert!(!replacement.io_gate.is_closed());
    controller.update_target(replacement);
    controller.tick(1002);
    let request = factory.emit(1100, 2.5).unwrap();
    assert_eq!(request.source_revision, next.revision());
    assert_eq!(factory.counters().0, 1);
}
