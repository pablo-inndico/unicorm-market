use super::*;
use std::{
    sync::{
        Condvar,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use v2_market_data_binance::{
    AdapterConfig, AdapterStatus, BinancePublicAdapter, BinanceSpotAdapter, ConnectionState,
    FuturesStreamRoute, OpenInterestConfig, OpenInterestPoller, SourceGenerationClock,
    SourceProvenance, SourceProvenanceAuthority, SpotAdapterConfig,
    Subscription as FuturesSubscription,
};
use v2_runtime_core::{
    BookDepth, DepthSnapshot, FailureCode, FuturesEvidenceSubscription, MarkPriceEvent,
    MarketEvent, MarketVisualProjector, MarketVisualSnapshot, NormalizedEvent, QueueSnapshot,
    SettingsRepository, SettingsSnapshot, TradeEvent,
};

static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

fn test_state() -> RuntimeState {
    let settings = SettingsPort::new();
    RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 2),
        settings,
        staged: SettingsCandidate::minimal("BTCUSDT"),
        repository: FileSettingsRepository::new(std::env::temp_dir().join(format!(
            "v2-service-test-{}-{}",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ))),
        status: "test".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    }
}

#[test]
fn adapter_configuration_is_unavailable_until_a_complete_snapshot_is_applied() {
    let state = test_state();
    assert!(market_adapter_authority(&state).is_none());
}

#[test]
fn applied_settings_split_futures_public_and_market_routes() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings");
    let authority = market_adapter_authority(&state).expect("adapter authority");
    let public = authority.futures_public_config.expect("public depth route");
    let market = authority
        .futures_market_config
        .expect("market evidence route");

    assert_eq!(public.route, FuturesStreamRoute::Public);
    assert_eq!(public.pair, "BTCUSDT");
    assert_eq!(public.subscriptions, vec![FuturesSubscription::Depth]);
    assert_eq!(market.route, FuturesStreamRoute::Market);
    assert_eq!(market.pair, "BTCUSDT");
    assert!(market.subscriptions.contains(&FuturesSubscription::Trades));
    assert!(
        market
            .subscriptions
            .contains(&FuturesSubscription::MarkPrice)
    );
    assert!(
        market
            .subscriptions
            .contains(&FuturesSubscription::Liquidations)
    );
    assert_eq!(public.source_revision, market.source_revision);
    assert_eq!(public.source_fingerprint, market.source_fingerprint);
}

#[test]
fn service_snapshot_exposes_canonical_and_supervision_state() {
    let mut state = test_state();
    state
        .runtime
        .accept_normalized_event(&NormalizedEvent::new(7, 7, 100, 105, "test-feed"))
        .expect("canonical event");
    state.runtime.supervise_open_positions_at(100);
    let snapshot = snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    assert_eq!(snapshot.canonical_revision, 7);
    assert_eq!(snapshot.canonical_lag_us, 5);
    assert_eq!(snapshot.ticks, 1);
    assert_eq!(snapshot.publication_queue.capacity, 2);
    assert_eq!(snapshot.publication_queue.depth, 1);
    assert_eq!(snapshot.market_state, "UNAVAILABLE");
    assert_eq!(snapshot.futures_market_state, "UNAVAILABLE");
    assert_eq!(snapshot.futures_market_source, "not started");
    assert_eq!(snapshot.futures_market_events, 0);
    assert_eq!(
        snapshot.futures_market_reason,
        "waiting for Binance Futures market stream"
    );
    assert_eq!(snapshot.operation_horizon_us, 600_000_000);
    assert_eq!(snapshot.fast_context_window_us, 120_000_000);
    assert_eq!(snapshot.slow_context_window_us, 3_600_000_000);
    assert!(snapshot.context_readiness.starts_with("STAGED"));
    assert_eq!(snapshot.barrier_status, "UNAVAILABLE");
    assert_eq!(snapshot.payoff_status, "UNAVAILABLE");
    assert_eq!(snapshot.explicit_cost_bps, 10.0);
    let wire = encode_operator_snapshot(&snapshot);
    let decoded = v2_runtime_core::decode_operator_snapshot(&wire).expect("round trip");
    assert_eq!(wire.split('|').count(), 245);
    assert_eq!(decoded.measurement_schema_version, 1);
    assert_eq!(decoded.market_visual, snapshot.market_visual);
    assert_eq!(decoded.evidence, snapshot.evidence);
    let mut unknown_fields = wire.split('|').collect::<Vec<_>>();
    unknown_fields[218] = "2";
    let unknown_measurement_wire = unknown_fields.join("|");
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&unknown_measurement_wire),
        Err("unsupported measurement schema version".to_owned())
    );
    let mut zero_fields = wire.split('|').collect::<Vec<_>>();
    zero_fields[218] = "0";
    let zero_measurement_wire = zero_fields.join("|");
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&zero_measurement_wire),
        Err("unsupported measurement schema version".to_owned())
    );
    let mut unknown_operator = wire.split('|').collect::<Vec<_>>();
    unknown_operator[219] = "3";
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&unknown_operator.join("|")),
        Err("unsupported operator schema version".to_owned())
    );
    let mut unknown_grid = wire.split('|').collect::<Vec<_>>();
    unknown_grid[229] = "2";
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&unknown_grid.join("|")),
        Err("unsupported instrument grid version".to_owned())
    );
    let mut invalid_coverage = wire.split('|').collect::<Vec<_>>();
    invalid_coverage[226] = "10001";
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&invalid_coverage.join("|")),
        Err("invalid view coverage".to_owned())
    );

    let mut legacy_fields = wire.split('|').take(218).collect::<Vec<_>>();
    legacy_fields[6] = "600";
    legacy_fields[7] = "120";
    legacy_fields[8] = "3600";
    legacy_fields[13] = "0";
    legacy_fields[77] = "120";
    let legacy = v2_runtime_core::decode_operator_snapshot(&legacy_fields.join("|"))
        .expect("legacy snapshot");
    assert_eq!(legacy.measurement_schema_version, 0);
    assert_eq!(legacy.operation_horizon_us, 600_000_000);
    assert_eq!(legacy.fast_context_window_us, 120_000_000);
    assert_eq!(legacy.slow_context_window_us, 3_600_000_000);
    assert_eq!(legacy.market_visual.reference_window_us, 120_000_000);
    assert_eq!(decoded.evidence_queue, snapshot.evidence_queue);
    assert_eq!(decoded.open_interest_queue, snapshot.open_interest_queue);
    assert_eq!(decoded.recorder_queue, snapshot.recorder_queue);
    assert_eq!(decoded.futures_market_state, snapshot.futures_market_state);
    assert_eq!(
        decoded.canonical_processing_latency,
        snapshot.canonical_processing_latency
    );
    let legacy_wire = wire.split('|').take(137).collect::<Vec<_>>().join("|");
    let legacy = v2_runtime_core::decode_operator_snapshot(&legacy_wire).expect("legacy snapshot");
    assert_eq!(legacy.canonical_processing_latency, Default::default());
}

#[test]
fn observation_appendix_is_optional_framed_and_strictly_validated() {
    let state = test_state();
    let mut snapshot = snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    let legacy = encode_operator_snapshot(&snapshot);
    assert_eq!(legacy.split('|').count(), 245);

    snapshot.observation_appendix = Some("obs1:3:616263".to_owned());
    let enabled = encode_operator_snapshot(&snapshot);
    assert_eq!(enabled.split('|').count(), 246);
    assert!(enabled.ends_with("|obs1:3:616263"));
    let decoded = v2_runtime_core::decode_operator_snapshot(&enabled).expect("valid appendix");
    assert_eq!(decoded.observation_appendix, snapshot.observation_appendix);
    assert_eq!(encode_operator_snapshot(&decoded), enabled);

    for invalid in [
        "obs2:3:616263",
        "obs1:3:61626",
        "obs1:3:61626A",
        "obs1:3:61626g",
        "obs1:4:616263",
    ] {
        let candidate = format!("{legacy}|{invalid}");
        assert!(
            v2_runtime_core::decode_operator_snapshot(&candidate).is_err(),
            "must reject {invalid}"
        );
    }

    let oversized = format!("{legacy}|obs1:65537:{}", "00".repeat(65_537));
    assert!(v2_runtime_core::decode_operator_snapshot(&oversized).is_err());
    assert!(
        v2_runtime_core::decode_operator_snapshot(&format!("{enabled}|extra")).is_err(),
        "only one final appendix field is allowed"
    );
}

#[test]
fn slice_c_operator_wire_has_strict_schema_three_and_appendix_counts() {
    let mut state = test_state();
    let policy = &mut state.staged.observation_policy;
    policy.funding_policy_sampler_enabled = true;
    policy.provider_basis_sampler_enabled = true;
    policy.funding_policy_poll_us = 240_000_000;
    policy.provider_basis_poll_us = 30_000_000;
    let mut snapshot = snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    assert_eq!(snapshot.operator_schema_version, 3);

    let wire = encode_operator_snapshot(&snapshot);
    assert_eq!(wire.split('|').count(), 257);
    let decoded = v2_runtime_core::decode_operator_snapshot(&wire).expect("schema three");
    assert!(decoded.funding_policy_sampler_enabled);
    assert!(decoded.provider_basis_sampler_enabled);
    assert_eq!(decoded.funding_policy_poll_us, 240_000_000);
    assert_eq!(decoded.provider_basis_poll_us, 30_000_000);
    assert_eq!(encode_operator_snapshot(&decoded), wire);

    snapshot.observation_appendix = Some("obs1:3:616263".to_owned());
    let appended = encode_operator_snapshot(&snapshot);
    assert_eq!(appended.split('|').count(), 258);
    assert_eq!(
        v2_runtime_core::decode_operator_snapshot(&appended)
            .expect("schema three appendix")
            .observation_appendix
            .as_deref(),
        Some("obs1:3:616263")
    );
    assert!(v2_runtime_core::decode_operator_snapshot(&format!("{appended}|extra")).is_err());
}

#[test]
fn service_snapshot_exposes_independent_futures_market_health() {
    let mut state = test_state();
    state.futures_market_status = Some(AdapterStatus {
        symbol: "BTCUSDT".to_owned(),
        state: ConnectionState::Streaming,
        source: "binance-market-futures".to_owned(),
        last_event_us: now_us(),
        last_sequence: 0,
        received_events: 42,
        parse_errors: 0,
        reconnects: 0,
        recovery_attempts: 0,
        reason: None,
        receive_lag_us: 125,
        receive_latency: Default::default(),
        observed_cadence_us: Some(1_000),
        channel_capacity: 1_024,
        channel_depth: 0,
        channel_high_water: 2,
        drops: 0,
        source_generation: 1,
        last_first_update_id: 0,
        last_previous_final_update_id: 0,
        loss_boundaries: 0,
        loss_source_generation: 0,
        loss_first_update_id: 0,
        loss_final_update_id: 0,
        loss_previous_final_update_id: 0,
        loss_lineage_overflows: 0,
        recovery_age_us: 0,
        recovery_cause: None,
        recovery_detail: None,
    });

    let snapshot = snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    assert_eq!(snapshot.futures_market_state, "STREAMING");
    assert_eq!(snapshot.futures_market_source, "binance-market-futures");
    assert_eq!(snapshot.futures_market_events, 42);
    assert_eq!(snapshot.futures_market_reason, "market stream active");
}

#[test]
fn visual_market_snapshot_survives_operator_wire_round_trip() {
    let mut state = test_state();
    let grid = v2_runtime_core::InstrumentGrid::decimal_atoms();
    state
        .runtime
        .accept_market_input(&MarketEvent::DepthSnapshot(DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 1,
            source_generation: 1,
            grid,
            bids: vec![grid.parse_exact_level("100", "2").unwrap()],
            asks: vec![grid.parse_exact_level("101", "1").unwrap()],
            exchange_time_us: 1_000_000,
            received_time_us: 1_000_000,
        }))
        .expect("snapshot");
    state
        .runtime
        .accept_market_input(&MarketEvent::Trade(TradeEvent {
            symbol: "BTCUSDT".to_owned(),
            trade_id: 2,
            price: 100.5,
            quantity: 0.25,
            exchange_time_us: 2_000_000,
            received_time_us: 2_000_000,
        }))
        .expect("trade");
    state
        .runtime
        .accept_market_input(&MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: "BTCUSDT".to_owned(),
            mark_price: 100.4,
            exchange_time_us: 3_000_000,
            received_time_us: 3_000_000,
        }))
        .expect("mark");

    let observation = state.runtime.market_observation().expect("observation");
    let mut projector =
        MarketVisualProjector::new(observation.reference_window_us, observation.visible_depth);
    projector.apply_observation(&observation);
    let visual = projector.snapshot();
    let expected = snapshot(&state, visual.clone(), 0);
    let reattached = snapshot(&state, visual, 0);
    assert_eq!(
        reattached.market_visual.price_series,
        expected.market_visual.price_series
    );
    let wire = encode_operator_snapshot(&expected);
    let actual = v2_runtime_core::decode_operator_snapshot(&wire).expect("round trip");
    assert_eq!(actual.market_visual, expected.market_visual);
    assert_eq!(actual.market_visual.last_trade_price, Some(100.5));
    assert_eq!(actual.market_visual.mark_price, Some(100.4));
    assert_eq!(actual.market_visual.bids[0].cumulative_quote, 200.0);
    assert_eq!(actual.market_visual.price_series.len(), 1);
}

#[test]
fn snapshot_client_reads_cache_while_runtime_state_is_locked() {
    let state = Arc::new(Mutex::new(test_state()));
    let projection = OperatorProjection::start();
    let cached = {
        let state = state.lock().expect("state");
        snapshot(&state, projection.snapshot(), projection.drops())
    };
    let published = Arc::new(RwLock::new(cached));
    let (server, mut client) = UnixStream::pair().expect("socket pair");
    client
        .set_read_timeout(Some(Duration::from_millis(100)))
        .expect("read timeout");
    let runtime_guard = state.lock().expect("hold runtime lock");
    let worker_state = Arc::clone(&state);
    let worker_published = Arc::clone(&published);
    thread::spawn(move || {
        handle_client(
            server,
            worker_state,
            worker_published,
            #[cfg(feature = "roadmap-6-analysis")]
            Arc::new(Mutex::new(book_analysis::lane::LaneCache::default())),
            projection,
            EvidencePipeline::start(1),
            #[cfg(feature = "roadmap-5e")]
            ObservationPipeline::new(),
        );
    });
    writeln!(client, "SNAPSHOT").expect("request");
    let mut response = String::new();
    BufReader::new(&client)
        .read_line(&mut response)
        .expect("cached response must not wait for runtime lock");
    assert!(response.starts_with("SNAP|"));
    drop(runtime_guard);
}

#[test]
fn concurrent_tui_reader_cannot_discard_the_next_complete_snapshot() {
    let mut initial = {
        let state = test_state();
        snapshot(
            &state,
            v2_runtime_core::MarketVisualSnapshot::unavailable(120_000_000),
            0,
        )
    };
    initial.ticks = 1;
    initial.publication_queue = saturated_queue();
    initial.persistence_queue = saturated_queue();
    initial.diagnostics_queue = saturated_queue();
    let published = Arc::new(RwLock::new(initial));
    let read_guard = published.read().expect("reader");
    let mut next = read_guard.clone();
    next.ticks = 2;
    let writer_cache = Arc::clone(&published);
    let writer = thread::spawn(move || publish_operator_cache(&writer_cache, next));

    thread::sleep(Duration::from_millis(10));
    assert!(
        !writer.is_finished(),
        "writer waits only on operator cache reader"
    );
    drop(read_guard);
    writer.join().expect("cache writer");

    let published = published.read().expect("published");
    assert_eq!(published.ticks, 2);
    assert_eq!(published.publication_queue.depth, 2);
    assert_eq!(published.persistence_queue.depth, 2);
    assert_eq!(published.diagnostics_queue.depth, 2);
}

#[test]
fn operator_refresh_retries_without_waiting_on_busy_runtime_state() {
    let state = Arc::new(Mutex::new(test_state()));
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(1);
    let initial = {
        let state = state.lock().expect("state");
        snapshot(&state, projection.snapshot(), projection.drops())
    };
    let published = Arc::new(RwLock::new(initial));
    let runtime_guard = state.lock().expect("busy runtime");

    assert!(!workers::try_refresh_operator_snapshot(
        &state,
        &projection,
        &evidence,
        &published,
        #[cfg(feature = "roadmap-5e")]
        &ObservationPipeline::new(),
    ));
    drop(runtime_guard);
    assert!(workers::try_refresh_operator_snapshot(
        &state,
        &projection,
        &evidence,
        &published,
        #[cfg(feature = "roadmap-5e")]
        &ObservationPipeline::new(),
    ));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn contended_observation_cache_preserves_the_last_complete_operator_snapshot() {
    let state = Arc::new(Mutex::new(test_state()));
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(1);
    let observation = ObservationPipeline::new();
    let settings = {
        let mut state = state.lock().unwrap();
        state.staged.observation_policy.executed_trade_bridge = true;
        state.staged.observation_policy.operator_appendix_enabled = true;
        execute(&mut state, OperatorCommand::Apply, &projection).unwrap();
        state.runtime.applied_settings_snapshot().unwrap().clone()
    };
    assert!(observation.apply_settings(settings));
    let initial = {
        let state = state.lock().expect("state");
        snapshot(&state, projection.snapshot(), projection.drops())
    };
    let published = Arc::new(RwLock::new(initial.clone()));

    observation.with_cache_write_lock(|| {
        let started = std::time::Instant::now();
        assert!(!workers::try_refresh_operator_snapshot(
            &state,
            &projection,
            &evidence,
            &published,
            &observation,
        ));
        assert!(started.elapsed() < Duration::from_millis(20));
        let mut runtime = state
            .try_lock()
            .expect("observation cache cannot remain under runtime state");
        runtime.runtime.supervise_open_positions_at(1);
    });
    assert_eq!(*published.read().unwrap(), initial);
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn contended_command_appendix_executes_once_and_returns_last_complete_snapshot() {
    let state = Arc::new(Mutex::new(test_state()));
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(1);
    let settings = {
        let mut state = state.lock().unwrap();
        state.staged.observation_policy.executed_trade_bridge = true;
        state.staged.observation_policy.operator_appendix_enabled = true;
        execute(&mut state, OperatorCommand::Apply, &projection).unwrap();
        state.runtime.applied_settings_snapshot().unwrap().clone()
    };
    let observation = ObservationPipeline::new();
    observation.apply_settings(settings);
    let mut initial = {
        let state = state.lock().unwrap();
        snapshot(&state, projection.snapshot(), projection.drops())
    };
    initial.observation_appendix = Some("obs1:0:".to_owned());
    let published = Arc::new(RwLock::new(initial.clone()));
    let initial_leverage = state.lock().unwrap().staged.leverage;
    let (server, mut client) = UnixStream::pair().unwrap();
    client
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let worker_state = Arc::clone(&state);
    let worker_published = Arc::clone(&published);
    let worker_projection = projection.clone();
    let worker_evidence = evidence.clone();
    let worker_observation = observation.clone();
    let worker = thread::spawn(move || {
        handle_client(
            server,
            worker_state,
            worker_published,
            #[cfg(feature = "roadmap-6-analysis")]
            Arc::new(Mutex::new(book_analysis::lane::LaneCache::default())),
            worker_projection,
            worker_evidence,
            worker_observation,
        );
    });

    observation.with_cache_write_lock(|| {
        writeln!(client, "LEV|2").unwrap();
        let mut response = String::new();
        BufReader::new(&client).read_line(&mut response).unwrap();
        let response = v2_runtime_core::decode_operator_snapshot(response.trim_end()).unwrap();
        assert_eq!(response.observation_appendix, initial.observation_appendix);
        assert_eq!(
            state.lock().unwrap().staged.leverage,
            initial_leverage + 2.0
        );
        assert_eq!(*published.read().unwrap(), initial);
    });
    drop(client);
    worker.join().unwrap();
}

struct BlockingSettingsRepository {
    entered: Arc<(Mutex<bool>, Condvar)>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl SettingsRepository for BlockingSettingsRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        Ok(None)
    }

    fn save(&self, _snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        let (entered, signal) = &*self.entered;
        *entered.lock().unwrap() = true;
        signal.notify_one();
        let (release, signal) = &*self.release;
        let mut released = release.lock().unwrap();
        while !*released {
            released = signal.wait(released).unwrap();
        }
        Ok(())
    }
}

#[test]
fn blocked_service_settings_io_does_not_hold_the_runtime_state_mutex() {
    let state = Arc::new(Mutex::new(test_state()));
    let plan = {
        let state = state.lock().unwrap();
        prepare_apply(&state).unwrap()
    };
    let entered = Arc::new((Mutex::new(false), Condvar::new()));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let repository = BlockingSettingsRepository {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    };
    let worker = thread::spawn(move || plan.persist_with_repository(&repository));
    let (flag, signal) = &*entered;
    let mut active = flag.lock().unwrap();
    while !*active {
        active = signal.wait(active).unwrap();
    }
    drop(active);

    let mut runtime = state
        .try_lock()
        .expect("runtime mutex must remain available during settings I/O");
    runtime.runtime.supervise_open_positions_at(1);
    assert_eq!(runtime.runtime.supervision().ticks, 1);
    drop(runtime);

    let (flag, signal) = &*release;
    *flag.lock().unwrap() = true;
    signal.notify_one();
    assert!(worker.join().unwrap().is_ok());
}

fn saturated_queue() -> QueueSnapshot {
    QueueSnapshot {
        capacity: 2,
        depth: 2,
        high_water_mark: 2,
        drops: 3,
        coalesced: 4,
        oldest_age_us: 5,
    }
}

#[test]
fn applying_depth_settings_updates_runtime_adapter_authority_and_operator_truth() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("persist L5");
    let staged_view =
        execute(&mut state, OperatorCommand::CycleBookDepth, &projection).expect("stage L10");
    assert!(!staged_view.context_readiness.starts_with("STAGED"));
    execute(&mut state, OperatorCommand::CycleBookDepth, &projection).expect("stage L20");
    let l20 = execute(&mut state, OperatorCommand::Apply, &projection).expect("apply L20");
    assert_eq!(state.runtime.market_snapshot().depth, BookDepth::L20);
    assert_eq!(l20.book_depth, "L20");
    assert_eq!(l20.applied_book_depth, "L20");

    for _ in 0..7 {
        execute(&mut state, OperatorCommand::CycleBookDepth, &projection).expect("cycle to L10");
    }
    let l10 = execute(&mut state, OperatorCommand::Apply, &projection).expect("apply L10");
    assert_eq!(state.runtime.market_snapshot().depth, BookDepth::L10);
    assert_eq!(l10.book_depth, "L10");
    assert_eq!(l10.applied_book_depth, "L10");

    state.staged = SettingsCandidate::minimal("ETHUSDT");
    let config = market_adapter_authority(&state)
        .expect("applied adapter authority")
        .futures_public_config
        .expect("public route");
    assert_eq!(config.symbol, "BTCUSDT");
    assert_eq!(config.pair, "BTCUSDT");
}

#[test]
fn adapter_restarts_only_when_its_applied_settings_projection_changes() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply baseline");
    let baseline = market_adapter_authority(&state).expect("baseline authority");
    assert!(!workers::adapter_requires_restart(None, &baseline));
    assert!(!workers::adapter_requires_restart(
        Some(&baseline),
        &baseline
    ));

    state.staged.leverage = 2.0;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply leverage");
    let leverage_only = market_adapter_authority(&state).expect("leverage authority");
    assert_ne!(baseline.source_revision, leverage_only.source_revision);
    assert_ne!(
        baseline.source_fingerprint,
        leverage_only.source_fingerprint
    );
    assert!(!workers::adapter_requires_restart(
        Some(&baseline),
        &leverage_only
    ));

    state.staged.observation_policy.executed_trade_bridge = true;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply observation policy");
    let observation_only = market_adapter_authority(&state).expect("observation authority");
    assert_ne!(
        leverage_only.source_fingerprint,
        observation_only.source_fingerprint
    );
    assert!(!workers::adapter_requires_restart(
        Some(&leverage_only),
        &observation_only
    ));

    state.staged.book_depth = BookDepth::L20;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply depth");
    let depth_change = market_adapter_authority(&state).expect("depth authority");
    assert_eq!(
        depth_change.source_revision,
        state
            .runtime
            .applied_settings_snapshot()
            .expect("applied settings")
            .revision()
    );
    assert!(!workers::adapter_requires_restart(
        Some(&baseline),
        &depth_change
    ));

    state.staged.set_pair("ETHUSDT").unwrap();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply pair");
    let pair_change = market_adapter_authority(&state).expect("pair authority");
    let pair_config = pair_change.futures_market_config.as_ref().unwrap();
    assert_eq!(
        (pair_config.symbol.as_str(), pair_config.pair.as_str()),
        ("ETHUSDT", "ETHUSDT")
    );
    assert!(workers::adapter_requires_restart(
        Some(&depth_change),
        &pair_change
    ));
}

#[test]
fn every_transport_setting_change_requires_an_adapter_restart() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply baseline");
    let mut active = market_adapter_authority(&state).expect("baseline authority");

    state.staged.open_interest_poll_us += 1_000_000;
    state.staged.open_interest_freshness_us += 1_000_000;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply OI cadence");
    let cadence = market_adapter_authority(&state).expect("cadence authority");
    assert!(workers::adapter_requires_restart(Some(&active), &cadence));
    active = cadence;

    state
        .staged
        .futures_evidence_subscriptions
        .retain(|value| *value != FuturesEvidenceSubscription::OpenInterest);
    execute(&mut state, OperatorCommand::Apply, &projection).expect("disable OI subscription");
    let futures_subscription = market_adapter_authority(&state).expect("subscription authority");
    assert!(workers::adapter_requires_restart(
        Some(&active),
        &futures_subscription
    ));
    active = futures_subscription;

    let mut spot_subscription = active.clone();
    spot_subscription
        .spot_config
        .as_mut()
        .expect("spot transport")
        .channel_capacity += 1;
    assert!(workers::adapter_requires_restart(
        Some(&active),
        &spot_subscription
    ));

    state.staged.reconnect_limit += 1;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("change reconnect limit");
    let reconnect = market_adapter_authority(&state).expect("reconnect authority");
    assert!(workers::adapter_requires_restart(Some(&active), &reconnect));
    active = reconnect;

    state.staged.recovery_backoff_us += 1;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("change recovery backoff");
    let backoff = market_adapter_authority(&state).expect("backoff authority");
    assert!(workers::adapter_requires_restart(Some(&active), &backoff));
}

#[test]
fn non_restarting_settings_update_rotates_every_live_adapter_provenance() {
    let provenance = SourceProvenanceAuthority::new(1, 10);
    let mut public_config = AdapterConfig::btcusdt();
    public_config.source_revision = 1;
    public_config.source_fingerprint = 10;
    public_config.reconnect_limit = 0;
    public_config.exchange_info_endpoint = "http://127.0.0.1:9".to_owned();
    let public = BinancePublicAdapter::start_with_generation_clock_and_provenance(
        public_config,
        SourceGenerationClock::default(),
        provenance.clone(),
    )
    .expect("public adapter handle");

    let mut market_config = AdapterConfig::btcusdt_market();
    market_config.source_revision = 1;
    market_config.source_fingerprint = 10;
    market_config.reconnect_limit = 0;
    market_config.exchange_info_endpoint = "http://127.0.0.1:9".to_owned();
    let market = BinancePublicAdapter::start_with_generation_clock_and_provenance(
        market_config,
        SourceGenerationClock::default(),
        provenance.clone(),
    )
    .expect("market adapter handle");

    let mut spot_config = SpotAdapterConfig::btcusdt();
    spot_config.source_revision = 1;
    spot_config.source_fingerprint = 10;
    spot_config.reconnect_limit = 0;
    spot_config.endpoint = "ws://127.0.0.1:9".to_owned();
    let spot = BinanceSpotAdapter::start_with_provenance_authority(spot_config, provenance.clone())
        .expect("spot adapter handle");

    let mut interest_config = OpenInterestConfig::btcusdt();
    interest_config.source_revision = 1;
    interest_config.source_fingerprint = 10;
    interest_config.endpoint = "http://127.0.0.1:9".to_owned();
    let interest =
        OpenInterestPoller::start_with_provenance_authority(interest_config, provenance.clone())
            .expect("interest poller handle");

    workers::refresh_adapter_provenance(&provenance, 2, 20);

    let expected = SourceProvenance::new(2, 20);
    assert_eq!(public.source_provenance(), expected);
    assert_eq!(market.source_provenance(), expected);
    assert_eq!(spot.source_provenance(), expected);
    assert_eq!(interest.source_provenance(), expected);
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn market_apply_plan_captures_one_complete_settings_identity() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    state.staged.observation_policy.executed_trade_bridge = true;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings");

    let (authority, settings) = crate::market_worker::market_apply_plan(&state);
    let authority = authority.expect("adapter authority");
    let settings = settings.expect("complete applied settings");
    assert_eq!(authority.source_revision, settings.revision());
    assert_eq!(authority.source_fingerprint, settings.fingerprint());
    assert!(std::sync::Arc::ptr_eq(
        &settings,
        state.runtime.applied_settings_snapshot().unwrap()
    ));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn captured_market_apply_plan_is_rejected_after_a_concurrent_settings_commit() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    state.staged.observation_policy.executed_trade_bridge = true;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings A");
    let (_, planned) = crate::market_worker::market_apply_plan(&state);

    state.staged.leverage = 2.0;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings B");

    assert!(!crate::market_worker::market_apply_plan_is_current(
        &state,
        planned.as_ref(),
    ));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn stale_market_plan_emits_no_observation_or_rpi_control_publication() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    state.staged.observation_policy.executed_trade_bridge = true;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings A");
    let (_, planned) = crate::market_worker::market_apply_plan(&state);
    let planned = planned.expect("planned settings A");
    let planned_revision = planned.revision();
    let planned_fingerprint = planned.fingerprint();
    let observation = crate::observation_pipeline::ObservationPipeline::new();
    assert!(observation.apply_settings(planned.clone()));

    state.staged.leverage = 2.0;
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings B");
    let state = std::sync::Arc::new(std::sync::Mutex::new(state));

    assert!(!crate::market_worker::apply_observation_plan_if_current(
        &state,
        &observation,
        &planned,
    ));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let snapshot = loop {
        if let Some(snapshot) = observation.snapshot() {
            break snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "unchanged owner did not publish its initial snapshot"
        );
        std::thread::yield_now();
    };
    assert_eq!(snapshot.settings_revision, planned_revision);
    assert_eq!(snapshot.settings_fingerprint, planned_fingerprint);
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn cross_revision_appendix_read_retains_the_entire_previous_operator_snapshot() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).unwrap();
    let a = state.runtime.applied_settings_snapshot().unwrap().clone();
    let observation = ObservationPipeline::new();
    assert!(observation.apply_settings(a));
    let previous = snapshot(&state, projection.snapshot(), projection.drops());
    let published = RwLock::new(previous.clone());
    state.staged.leverage = 3.0;
    execute(&mut state, OperatorCommand::Apply, &projection).unwrap();
    let newer = snapshot(&state, projection.snapshot(), projection.drops());
    assert_ne!(newer.applied_fingerprint, previous.applied_fingerprint);
    let actual = finalize_command_snapshot(&published, newer, &observation).unwrap();
    assert_eq!(
        actual, previous,
        "core fields must not advance with an old/absent appendix plan"
    );
    assert_eq!(*published.read().unwrap(), previous);
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn failed_diagnostic_sink_does_not_abort_the_next_operator_composite_publication() {
    struct BrokenSink(usize);
    impl std::io::Write for BrokenSink {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            self.0 += 1;
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "controlled diagnostic sink failure",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).unwrap();
    let observation = ObservationPipeline::new();
    assert!(observation.apply_settings(state.runtime.applied_settings_snapshot().unwrap().clone()));
    let published = RwLock::new(snapshot(&state, projection.snapshot(), projection.drops()));
    state
        .runtime
        .accept_normalized_event(&NormalizedEvent::new(1, 1, 100, 101, "sink fixture"))
        .unwrap();
    let state = Mutex::new(state);
    let evidence = EvidencePipeline::start(8);
    let mut sink = BrokenSink(0);
    crate::workers_observer::write_observation_diagnostic_to(
        &mut sink,
        "controlled bounded diagnostic",
    );
    assert!(sink.0 > 0);
    assert!(crate::workers_observer::try_refresh_operator_snapshot(
        &state,
        &projection,
        &evidence,
        &published,
        &observation,
    ));
    assert_eq!(published.read().unwrap().canonical_revision, 1);
}

#[test]
fn applying_mixed_settings_publishes_one_exact_runtime_authority() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    let mut candidate = SettingsCandidate::minimal("ETHUSDT");
    candidate.leverage = 4.0;
    candidate.operation_horizon_us = 900_000_000;
    candidate.entry_fee_bps = 4.0;
    candidate.exit_fee_bps = 6.0;
    candidate.book_depth = BookDepth::L20;
    candidate.stale_after_us = 1_750_000;
    candidate.reconnect_limit = 11;
    candidate.recovery_backoff_us = 375_000;
    candidate.minimum_expected_utility_bps = 3.0;
    state.staged = candidate.clone();

    let applied = execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings");
    let accepted = state
        .settings
        .accepted_snapshot()
        .expect("accepted snapshot");
    let runtime = state
        .runtime
        .applied_settings_snapshot()
        .expect("runtime settings");

    assert_eq!(accepted.candidate(), &candidate);
    assert_eq!(runtime.candidate(), &candidate);
    assert_eq!(applied.applied_revision, Some(accepted.revision()));
    assert_eq!(applied.applied_fingerprint, Some(accepted.fingerprint()));
    assert_eq!(applied.settings_sync_state, "IN SYNC");

    state.staged.leverage = 5.0;
    let pending = snapshot(&state, projection.snapshot(), projection.drops());
    assert_eq!(pending.leverage, 5.0);
    assert_eq!(pending.applied_leverage, 4.0);
    assert_eq!(pending.settings_sync_state, "PENDING APPLY");
    assert_eq!(
        state
            .runtime
            .applied_settings_snapshot()
            .expect("unchanged runtime settings")
            .fingerprint(),
        accepted.fingerprint()
    );
}

#[test]
fn opening_a_session_pins_the_same_snapshot_used_by_runtime_consumers() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    execute(&mut state, OperatorCommand::Apply, &projection).expect("apply settings");
    let opened = execute(&mut state, OperatorCommand::Open, &projection).expect("open session");
    let loaded = state.settings.loaded_snapshot().expect("loaded settings");
    let applied = state
        .runtime
        .applied_settings_snapshot()
        .expect("runtime settings");

    assert!(Arc::ptr_eq(&loaded, applied));
    assert!(Arc::ptr_eq(
        applied,
        state
            .runtime
            .market_settings_snapshot()
            .expect("market settings")
    ));
    assert!(Arc::ptr_eq(
        applied,
        state
            .runtime
            .context_settings_snapshot()
            .expect("context settings")
    ));
    assert_eq!(loaded.fingerprint(), applied.fingerprint());
    assert_eq!(opened.applied_fingerprint, Some(loaded.fingerprint()));
    assert_eq!(opened.settings_sync_state, "PINNED / IN SYNC");
}

#[test]
fn cycling_pair_preserves_every_other_staged_setting() {
    let mut state = test_state();
    let projection = OperatorProjection::start();
    state.staged.leverage = 8.0;
    state.staged.entry_fee_bps = 3.5;
    state.staged.book_depth = BookDepth::L20;

    execute(&mut state, OperatorCommand::CyclePair, &projection).expect("cycle pair");

    assert_eq!(state.staged.pair().as_str(), "ETHUSDT");
    assert_eq!(state.staged.leverage, 8.0);
    assert_eq!(state.staged.entry_fee_bps, 3.5);
    assert_eq!(state.staged.book_depth, BookDepth::L20);
}
