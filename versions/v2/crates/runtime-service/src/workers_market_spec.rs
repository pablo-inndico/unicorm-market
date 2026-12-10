use super::*;
use v2_market_data_binance::{AdapterStatus, ConnectionState};
#[cfg(feature = "roadmap-5e")]
use v2_market_data_binance::{
    AggregateTradeCompanion, AggregateTradeCompanionDisposition, AggregateTradeIdentityProvenance,
    FuturesMarketFamily,
};
#[cfg(feature = "roadmap-5e")]
use v2_runtime_core::{AggressorSide, AggressorTradeEvent, SourceIdentity, SourceVenue};
use v2_runtime_core::{
    BookDepth, BookValidity, DepthSnapshot, InstrumentGrid, LatencyDistribution,
    MarketApplyOutcome, MarketEvent, SessionRuntime, SettingsCandidate, SettingsPort, TradeEvent,
};

fn snapshot(generation: u64, sequence: u64, quantity: &str) -> MarketEvent {
    let grid = InstrumentGrid::decimal_atoms();
    MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: sequence,
        source_generation: generation,
        grid,
        bids: vec![grid.parse_exact_level("100", quantity).unwrap()],
        asks: vec![grid.parse_exact_level("101", quantity).unwrap()],
        exchange_time_us: sequence,
        received_time_us: sequence,
    })
}

fn recovery_status(cause: Option<&str>) -> AdapterStatus {
    AdapterStatus {
        symbol: "BTCUSDT".to_owned(),
        state: ConnectionState::Recovering,
        source: "binance-public-futures".to_owned(),
        last_event_us: 100,
        last_sequence: 100,
        received_events: 1,
        parse_errors: 0,
        reconnects: 1,
        recovery_attempts: 1,
        reason: None,
        receive_lag_us: 0,
        receive_latency: LatencyDistribution::default(),
        observed_cadence_us: None,
        channel_capacity: 1,
        channel_depth: 1,
        channel_high_water: 1,
        drops: 1,
        source_generation: 2,
        last_first_update_id: 100,
        last_previous_final_update_id: 99,
        loss_boundaries: 1,
        loss_source_generation: 2,
        loss_first_update_id: 101,
        loss_final_update_id: 101,
        loss_previous_final_update_id: 100,
        loss_lineage_overflows: 0,
        recovery_age_us: 10,
        recovery_cause: cause.map(str::to_owned),
        recovery_detail: None,
    }
}

#[test]
fn adapter_loss_revokes_authority_until_a_fresh_generation_snapshot_arrives() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings, 8);
    let mut observed_losses = 0;
    assert_eq!(
        runtime.accept_market_input(&snapshot(1, 100, "1")).unwrap(),
        MarketApplyOutcome::Accepted
    );

    assert!(reconcile_depth_recovery(
        &mut runtime,
        &recovery_status(Some("depth admission queue full")),
        &mut observed_losses,
    ));
    assert_eq!(
        runtime.market_snapshot().validity,
        BookValidity::GapDetected
    );
    assert_eq!(
        runtime.accept_market_input(&snapshot(1, 200, "9")).unwrap(),
        MarketApplyOutcome::Unavailable
    );
    assert_eq!(runtime.market_snapshot().bids[0].quantity, 1.0);

    assert_eq!(
        runtime.accept_market_input(&snapshot(2, 300, "2")).unwrap(),
        MarketApplyOutcome::Accepted
    );
    let recovered = runtime.market_snapshot();
    assert_eq!(recovered.validity, BookValidity::Valid);
    assert_eq!(recovered.source_generation, 2);
    assert_eq!(recovered.bids[0].quantity, 2.0);
    assert!(!reconcile_depth_recovery(
        &mut runtime,
        &recovery_status(None),
        &mut observed_losses,
    ));
    assert_eq!(recovered.depth, BookDepth::L5);
}

#[test]
fn recovery_control_is_bounded_while_other_ingress_and_supervision_continue() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings, 8);
    runtime
        .accept_market_input(&snapshot(1, 100, "1"))
        .expect("initial snapshot");
    let status = recovery_status(Some("depth admission queue full"));
    let mut observed_losses = 0;
    let started = std::time::Instant::now();

    for index in 0..10_000_u64 {
        reconcile_depth_recovery(&mut runtime, &status, &mut observed_losses);
        assert_eq!(
            runtime
                .accept_market_input(&MarketEvent::Trade(TradeEvent {
                    symbol: "BTCUSDT".to_owned(),
                    trade_id: index + 1,
                    price: 100.5,
                    quantity: 1.0,
                    exchange_time_us: 1_000 + index,
                    received_time_us: 1_000 + index,
                }))
                .unwrap(),
            MarketApplyOutcome::Accepted
        );
        runtime.supervise_open_positions_at(2_000 + index);
    }

    let elapsed = started.elapsed();
    assert_eq!(
        runtime.market_snapshot().validity,
        BookValidity::GapDetected
    );
    assert_eq!(runtime.supervision().ticks, 10_000);
    assert_eq!(runtime.supervision().market_events_accepted, 10_001);
    eprintln!(
        "recovery_control_benchmark iterations=10000 elapsed_us={} ns_per_iteration={}",
        elapsed.as_micros(),
        elapsed.as_nanos() / 10_000
    );
}

#[test]
fn canonical_depth_rejection_is_returned_to_the_adapter_owner() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut runtime = SessionRuntime::new(settings.clone(), 8);
    runtime.apply_settings_snapshot(shared);
    let state = Arc::new(Mutex::new(RuntimeState {
        settings,
        staged: SettingsCandidate::minimal("BTCUSDT"),
        repository: v2_runtime_core::FileSettingsRepository::new(
            std::env::temp_dir().join("v2-canonical-rejection-settings"),
        ),
        runtime,
        status: "test".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(8);
    #[cfg(feature = "roadmap-5e")]
    let observation = crate::observation_pipeline::ObservationPipeline::new();
    assert!(
        accept_polled_event(
            &state,
            &projection,
            &evidence,
            Some(snapshot(1, 100, "1")),
            #[cfg(feature = "roadmap-5e")]
            None,
            #[cfg(feature = "roadmap-5e")]
            &observation,
        )
        .is_none()
    );
    let grid = InstrumentGrid::decimal_atoms();
    let crossed = MarketEvent::Depth(v2_runtime_core::DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 100,
        final_update_id: 101,
        previous_final_update_id: Some(100),
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("102", "1").unwrap()],
        asks: vec![],
        exchange_time_us: 101,
        received_time_us: 101,
    });

    let rejected = accept_polled_event(
        &state,
        &projection,
        &evidence,
        Some(crossed),
        #[cfg(feature = "roadmap-5e")]
        None,
        #[cfg(feature = "roadmap-5e")]
        &observation,
    )
    .expect("canonical rejection must reach the adapter owner");
    assert_eq!(rejected.source_generation, 1);
    assert_eq!(rejected.final_update_id, 101);
    assert!(rejected.reason.contains("crossed"));
    assert_ne!(
        state.lock().unwrap().runtime.market_snapshot().validity,
        BookValidity::Valid
    );
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn accepted_canonical_trade_publishes_its_atomic_companion_only_after_acceptance() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let shared = port.apply(candidate.clone()).unwrap();
    let mut runtime = SessionRuntime::new(port.clone(), 8);
    runtime.apply_settings_snapshot(shared.clone());
    let state = Arc::new(Mutex::new(RuntimeState {
        settings: port,
        staged: candidate,
        repository: v2_runtime_core::FileSettingsRepository::new(
            std::env::temp_dir().join("v2-accepted-companion-settings"),
        ),
        runtime,
        status: "test".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(8);
    let observation = crate::observation_pipeline::ObservationPipeline::new();
    observation.apply_settings(shared.clone());
    let now = crate::now_us();
    let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence: 77,
            event_time_us: now - 5,
            receive_time_us: now,
            source_revision: shared.revision(),
            source_fingerprint: shared.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.25,
        quantity: 2.0,
    });
    let companion = AggregateTradeCompanion::new(
        FuturesMarketFamily::UsdM,
        AggregateTradeIdentityProvenance::PayloadVerified,
        false,
        "BTCUSDT",
        77,
        now - 5,
        now,
        100.25,
        2.0,
        Some(1.0),
        false,
        3,
        shared.revision(),
        shared.fingerprint(),
    )
    .unwrap();
    assert!(
        accept_polled_event(
            &state,
            &projection,
            &evidence,
            Some(event),
            Some(AggregateTradeCompanionDisposition::Available(companion)),
            &observation,
        )
        .is_none()
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        if observation
            .snapshot()
            .is_some_and(|snapshot| snapshot.metrics.len() == 2)
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(
        state
            .lock()
            .unwrap()
            .runtime
            .supervision()
            .market_events_accepted,
        1
    );
}

#[test]
#[cfg(feature = "roadmap-5e")]
fn buffered_trade_envelope_rotates_canonical_and_companion_provenance_together() {
    let port = SettingsPort::new();
    let mut prior_candidate = SettingsCandidate::minimal("BTCUSDT");
    prior_candidate.observation_policy.executed_trade_bridge = true;
    let prior = port.apply(prior_candidate.clone()).unwrap();
    let mut current_candidate = prior_candidate;
    current_candidate.leverage = 2.0;
    let current = port.apply(current_candidate.clone()).unwrap();
    let mut runtime = SessionRuntime::new(port.clone(), 8);
    runtime.apply_settings_snapshot(current.clone());
    let state = Arc::new(Mutex::new(RuntimeState {
        settings: port,
        staged: current_candidate,
        repository: v2_runtime_core::FileSettingsRepository::new(
            std::env::temp_dir().join("v2-buffered-envelope-provenance"),
        ),
        runtime,
        status: "test".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let current_authority = crate::market_adapter_authority(&state.lock().unwrap()).unwrap();
    assert_ne!(prior.revision(), current_authority.source_revision);
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(8);
    let observation = crate::observation_pipeline::ObservationPipeline::new();
    observation.apply_settings(current.clone());
    let now = crate::now_us();
    let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence: 77,
            event_time_us: now - 5,
            receive_time_us: now,
            source_revision: prior.revision(),
            source_fingerprint: prior.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.25,
        quantity: 2.0,
    });
    let companion = AggregateTradeCompanion::new(
        FuturesMarketFamily::UsdM,
        AggregateTradeIdentityProvenance::PayloadVerified,
        false,
        "BTCUSDT",
        77,
        now - 5,
        now,
        100.25,
        2.0,
        Some(1.0),
        false,
        3,
        prior.revision(),
        prior.fingerprint(),
    )
    .unwrap();

    assert!(
        accept_polled_event(
            &state,
            &projection,
            &evidence,
            Some(event),
            Some(AggregateTradeCompanionDisposition::Available(companion)),
            &observation,
        )
        .is_none()
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while evidence.status().queue.depth != 0
        || evidence.status().snapshot.source_revision != current.revision()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "evidence worker must drain the accepted envelope"
        );
        std::thread::yield_now();
    }
    let source = loop {
        let evidence_snapshot = evidence.status().snapshot;
        if let Some(source) = observation.snapshot().and_then(|snapshot| {
            snapshot
                .families
                .iter()
                .find_map(|family| family.last_source)
        }) && evidence_snapshot.source_revision == current.revision()
            && observation
                .snapshot()
                .is_some_and(|snapshot| snapshot.metrics.len() == 2)
        {
            break source;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "both projections must preserve one current provenance pair"
        );
        std::thread::yield_now();
    };
    assert_eq!(source.settings_revision, current.revision());
    assert_eq!(source.settings_fingerprint, current.fingerprint());
    let evidence_snapshot = evidence.status().snapshot;
    assert_eq!(evidence_snapshot.source_revision, source.settings_revision);
    assert_eq!(
        evidence_snapshot.source_fingerprint,
        source.settings_fingerprint
    );
    assert_eq!(observation.snapshot().unwrap().metrics.len(), 2);
}

#[test]
fn depth_generation_floor_retains_failed_attempt_high_water() {
    assert_eq!(
        crate::market_adapter_control::depth_generation_floor(7, 4, 0),
        7
    );
    assert_eq!(
        crate::market_adapter_control::depth_generation_floor(7, 4, 9),
        9
    );
}

#[test]
fn generation_tracker_survives_adapter_clear_and_never_regresses() {
    let mut tracker = crate::market_adapter_control::DepthGenerationTracker::default();
    tracker.observe(7);
    assert_eq!(tracker.floor(4, 0), 7);
    tracker.observe(9);
    assert_eq!(tracker.floor(4, 0), 9);
    tracker.observe(2);
    assert_eq!(tracker.floor(8, 0), 9);
}

#[test]
fn one_depth_boundary_becomes_one_exact_attributed_loss() {
    let status = recovery_status(Some("admission-full"));
    let boundary = v2_market_data_binance::AdapterLossBoundary {
        boundary_id: 1,
        cause: "admission-full".to_owned(),
        source_generation: 2,
        first_update_id: 101,
        final_update_id: 101,
        previous_final_update_id: Some(100),
    };
    let loss = depth_loss_attribution(&status, &boundary, 123);
    assert_eq!(loss.count, 1);
    assert_eq!(loss.source_generation, 2);
    assert_eq!(loss.first_sequence, 101);
    assert_eq!(loss.final_sequence, 101);
    assert_eq!(loss.previous_sequence, Some(100));
    assert_eq!(loss.stage, "adapter-depth-admission-full");
}
