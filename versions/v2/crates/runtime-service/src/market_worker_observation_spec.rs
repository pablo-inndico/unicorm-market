use super::*;
use v2_runtime_core::{
    FileSettingsRepository, NormalizedEvent, SessionRuntime, SettingsCandidate, SettingsPort,
};

#[test]
fn committed_pending_and_same_revision_maintenance_allow_canonical_processing_to_continue() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let a = settings.apply(candidate.clone()).unwrap();
    let runtime = SessionRuntime::new(settings.clone(), 8);
    let state = Arc::new(Mutex::new(RuntimeState {
        settings: settings.clone(),
        staged: candidate.clone(),
        repository: FileSettingsRepository::new(
            std::env::temp_dir().join("unused-pending-worker-fixture"),
        ),
        runtime,
        status: "pending fixture".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let observation = ObservationPipeline::new();
    let mut worker = MarketWorker::new(observation.clone());
    let evidence = EvidencePipeline::start(8);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !worker.apply_settings(&state, &evidence) || !observation.ordinary_ready_for_test(&a) {
        assert!(Instant::now() < deadline, "initial ordinary activation");
        std::thread::yield_now();
    }
    let held_source = observation.active_ingress_for_test();
    candidate.leverage = 2.0;
    let b = settings.apply(candidate).unwrap();
    state.lock().unwrap().runtime.reconfigure_from_settings();
    assert!(
        worker.apply_settings(&state, &evidence),
        "committed Pending cannot skip canonical polling"
    );
    assert_eq!(worker.observed_settings_revision, Some(b.revision()));
    assert!(!observation.ordinary_ready_for_test(&b));
    for ordinal in 1..=4 {
        assert!(
            worker.apply_settings(&state, &evidence),
            "same revision Pending is maintenance"
        );
        let mut state = state.lock().unwrap();
        state
            .runtime
            .accept_normalized_event(&NormalizedEvent::new(
                ordinal,
                ordinal,
                100,
                101,
                "canonical fixture",
            ))
            .unwrap();
        state.runtime.supervise_open_positions_at(100 + ordinal);
    }
    assert_eq!(state.lock().unwrap().runtime.canonical_revision(), 4);
    assert_eq!(state.lock().unwrap().runtime.supervision().ticks, 4);
    drop(held_source);
    while !observation.ordinary_ready_for_test(&b) {
        worker.apply_settings(&state, &evidence);
        assert!(
            Instant::now() < deadline,
            "same-revision retry did not activate B"
        );
        std::thread::yield_now();
    }
    assert_eq!(worker.observed_settings_revision, Some(b.revision()));
}

#[test]
fn busy_runtime_guard_rejects_stale_activation_without_waiting_or_mutating_pipeline() {
    let settings = SettingsPort::new();
    let applied = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let state = Arc::new(Mutex::new(RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 8),
        settings,
        staged: applied.candidate().clone(),
        repository: FileSettingsRepository::new(
            std::env::temp_dir().join("unused-busy-worker-fixture"),
        ),
        status: "busy fixture".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let observation = ObservationPipeline::new();
    let _guard = state.lock().unwrap();
    assert!(!apply_observation_plan_if_current(
        &state,
        &observation,
        &applied
    ));
    assert!(observation.snapshot().is_none());
}

#[test]
fn market_disabled_turn_installs_and_maintains_new_settings_without_polling_canonical_sources() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let a = settings.apply(candidate.clone()).unwrap();
    let state = Arc::new(Mutex::new(RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 8),
        settings: settings.clone(),
        staged: candidate.clone(),
        repository: FileSettingsRepository::new(
            std::env::temp_dir().join("unused-disabled-worker-fixture"),
        ),
        status: "disabled fixture".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let observation = ObservationPipeline::new();
    let mut worker = MarketWorker::new(observation.clone());
    let evidence = EvidencePipeline::start(8);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !worker.apply_settings(&state, &evidence) || !observation.ordinary_ready_for_test(&a) {
        assert!(Instant::now() < deadline, "initial A activation");
        std::thread::yield_now();
    }
    let held_a = observation.active_ingress_for_test();
    state.lock().unwrap().market_enabled = false;
    candidate.leverage = 3.0;
    let b = settings.apply(candidate).unwrap();
    state.lock().unwrap().runtime.reconfigure_from_settings();
    // Exercise the exact disabled branch used by run, not explicit apply.
    worker.disabled_turn(&state, &evidence);
    assert!(
        !observation.ordinary_ready_for_test(&a),
        "A must be retired while market polling is off"
    );
    assert!(
        !observation.ordinary_ready_for_test(&b),
        "held A requires metadata-only B"
    );
    drop(held_a);
    while !observation.ordinary_ready_for_test(&b) {
        worker.disabled_turn(&state, &evidence);
        assert!(
            Instant::now() < deadline,
            "disabled turns stranded latest B"
        );
        std::thread::yield_now();
    }
    assert!(!state.lock().unwrap().market_enabled);
    assert_eq!(state.lock().unwrap().runtime.canonical_revision(), 0);
    assert!(worker.active_authority.is_none());
    assert!(worker.public_adapter.is_none() && worker.market_adapter.is_none());
    assert!(worker.spot_adapter.is_none() && worker.interest_poller.is_none());
}

#[path = "market_worker_observation_spec/public_live_spec.rs"]
mod public_live;
