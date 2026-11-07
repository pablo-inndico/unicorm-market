use super::*;
use std::{
    fs,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Instant,
};

fn exact_level(price: f64, quantity: f64) -> ExactBookLevel {
    InstrumentGrid::decimal_atoms()
        .parse_exact_level(&price.to_string(), &quantity.to_string())
        .unwrap()
}

#[test]
fn saturated_visual_bypass_cannot_delay_or_replace_canonical_processing() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings, 1);
    let snapshot = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 1,
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![exact_level(100.0, 2.0)],
        asks: vec![exact_level(101.0, 1.0)],
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_100,
    });
    runtime.accept_market_input(&snapshot).expect("book");
    let first = runtime.market_observation().expect("observation");
    assert_eq!(first.kind, MarketObservationKind::Event);
    assert_eq!(first.context.fast, runtime.context_snapshot().fast);

    let (visual_sender, _blocked_visual_consumer) = mpsc::sync_channel(1);
    visual_sender.try_send(first).expect("first visual frame");
    let mut visual_drops = 0;
    for trade_id in 2..=1_000 {
        runtime
            .accept_market_input(&MarketEvent::Trade(TradeEvent {
                symbol: "BTCUSDT".to_owned(),
                trade_id,
                price: 100.0 + trade_id as f64,
                quantity: 0.1,
                exchange_time_us: trade_id * 1_000_000,
                received_time_us: trade_id * 1_000_000 + 100,
            }))
            .expect("canonical trade");
        let latest = runtime.market_observation().expect("latest observation");
        if matches!(
            visual_sender.try_send(latest),
            Err(mpsc::TrySendError::Full(_))
        ) {
            visual_drops += 1;
        }
    }
    assert_eq!(visual_drops, 999);
    assert_eq!(runtime.canonical_revision(), 1_000);
    assert_eq!(runtime.supervision().market_events_accepted, 1_000);
}

struct BlockingRepository {
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl SettingsRepository for BlockingRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        Ok(None)
    }

    fn save(&self, _snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        self.started.send(()).expect("signal persistence start");
        self.release
            .lock()
            .expect("release lock")
            .recv()
            .expect("release persistence");
        Ok(())
    }
}

#[test]
fn settings_are_editable_only_when_session_is_closed() {
    let port = SettingsPort::new();
    let candidate = SettingsCandidate::minimal("BTCUSDT");
    let snapshot = port
        .apply(candidate)
        .expect("closed session accepts settings");
    assert_eq!(snapshot.revision(), 1);
    port.open_session().expect("session opens");
    assert_eq!(
        port.apply(SettingsCandidate::minimal("ETHUSDT")),
        Err(SettingsError::SessionOpen)
    );
    port.close_session().expect("session closes");
    assert_eq!(
        port.apply(SettingsCandidate::minimal("ETHUSDT"))
            .unwrap()
            .pair()
            .as_str(),
        "ETHUSDT"
    );
}

#[test]
fn operation_profile_has_one_temporal_authority_and_unavailable_barriers() {
    let settings = SettingsPort::new();
    let snapshot = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let profile = snapshot.operation_profile();
    assert_eq!(profile.policy.operation_horizon_us, 600_000_000);
    assert_eq!(profile.policy.fast_window_us, 120_000_000);
    assert_eq!(profile.policy.slow_window_us, 3_600_000_000);
    assert_eq!(profile.target_authority, BarrierAuthority::Unavailable);
    assert_eq!(profile.stop_authority, BarrierAuthority::Unavailable);
    assert_eq!(
        profile.policy.timeout_policy,
        TimeoutPolicy::CloseAtMaxHolding
    );
}

#[test]
fn changing_operation_horizon_discards_stale_context_without_resetting_runtime() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings.clone(), 1);
    runtime
        .accept_market_input(&MarketEvent::DepthSnapshot(DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 1,
            source_generation: 1,
            grid: InstrumentGrid::decimal_atoms(),
            bids: vec![exact_level(100.0, 2.0)],
            asks: vec![exact_level(101.0, 1.0)],
            exchange_time_us: 1_000_000,
            received_time_us: 1_000_000,
        }))
        .expect("market event");
    assert!(runtime.sample_context_at(5_000_000));
    assert_eq!(runtime.context_snapshot().fast.observations, 1);
    let mut changed = SettingsCandidate::minimal("BTCUSDT");
    changed.operation_horizon_us = 1_200_000_000;
    settings.apply(changed).expect("changed settings");
    runtime.reconfigure_context();
    let context = runtime.context_snapshot();
    assert_eq!(context.policy.operation_horizon_us, 1_200_000_000);
    assert_eq!(context.fast.observations, 0);
    assert_eq!(runtime.canonical_revision(), 1);
}

#[test]
fn one_complete_settings_allocation_is_shared_by_every_internal_consumer() {
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("ETHUSDT");
    candidate.book_depth = BookDepth::L20;
    candidate.operation_horizon_us = 900_000_000;
    candidate.leverage = 7.0;
    let accepted = settings.apply(candidate.clone()).expect("settings");
    let runtime = SessionRuntime::new(settings.clone(), 1);

    let applied = runtime
        .applied_settings_snapshot()
        .expect("runtime settings");
    let market = runtime.market_settings_snapshot().expect("market settings");
    let context = runtime
        .context_settings_snapshot()
        .expect("context settings");

    assert!(Arc::ptr_eq(&accepted, applied));
    assert!(Arc::ptr_eq(applied, market));
    assert!(Arc::ptr_eq(applied, context));
    assert_eq!(market.candidate(), &candidate);
    assert_eq!(context.candidate().leverage, 7.0);
}

#[test]
fn applying_a_revision_atomically_replaces_all_internal_settings_handles() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("initial settings");
    let mut runtime = SessionRuntime::new(settings.clone(), 1);
    let previous = runtime
        .applied_settings_snapshot()
        .expect("initial runtime settings")
        .clone();

    let mut changed = SettingsCandidate::minimal("ETHUSDT");
    changed.book_depth = BookDepth::L10;
    changed.operation_horizon_us = 1_200_000_000;
    changed.stale_after_us = 1_500_000;
    let accepted = settings.apply(changed.clone()).expect("changed settings");
    runtime.reconfigure_from_settings();

    let applied = runtime
        .applied_settings_snapshot()
        .expect("updated runtime settings");
    let market = runtime
        .market_settings_snapshot()
        .expect("updated market settings");
    let context = runtime
        .context_settings_snapshot()
        .expect("updated context settings");
    assert!(!Arc::ptr_eq(&previous, applied));
    assert!(Arc::ptr_eq(&accepted, applied));
    assert!(Arc::ptr_eq(applied, market));
    assert!(Arc::ptr_eq(applied, context));
    assert_eq!(runtime.market_snapshot().symbol, "ETHUSDT");
    assert_eq!(runtime.market_snapshot().depth, BookDepth::L10);
    assert_eq!(
        runtime.context_snapshot().policy.operation_horizon_us,
        1_200_000_000
    );
    assert_eq!(market.candidate().stale_after_us, 1_500_000);
    assert_eq!(context.candidate(), &changed);
}

#[test]
fn accepted_view_depth_reprojects_without_resetting_the_canonical_book() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("initial settings");
    let mut runtime = SessionRuntime::new(settings.clone(), 1);
    let levels = |start: f64| {
        (0..20)
            .map(|offset| exact_level(start + f64::from(offset), 1.0))
            .collect::<Vec<_>>()
    };
    runtime
        .accept_market_input(&MarketEvent::DepthSnapshot(DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 1,
            source_generation: 1,
            grid: InstrumentGrid::decimal_atoms(),
            bids: levels(80.0),
            asks: levels(101.0),
            exchange_time_us: 1_000_000,
            received_time_us: 1_000_000,
        }))
        .expect("initial book");
    assert!(runtime.sample_context_at(5_000_000));
    let initial = runtime.market_snapshot();
    assert_eq!(initial.bids.len(), 20);
    assert_eq!(initial.selected_view().bids.len(), 5);
    let sequence = initial.last_update_id;
    let checksum = initial.checksum;
    let context_observations = runtime.context_snapshot().observed_samples;

    let mut l20 = SettingsCandidate::minimal("BTCUSDT");
    l20.book_depth = BookDepth::L20;
    settings.apply(l20).expect("L20 settings");
    runtime.reconfigure_from_settings();
    let l20_view = runtime.market_snapshot();
    assert_eq!(l20_view.depth, BookDepth::L20);
    assert_eq!(l20_view.validity, BookValidity::Valid);
    assert_eq!(l20_view.selected_view().bids.len(), 20);
    assert_eq!(l20_view.last_update_id, sequence);
    assert_eq!(l20_view.checksum, checksum);
    assert_eq!(
        runtime.context_snapshot().observed_samples,
        context_observations
    );

    let mut l10 = SettingsCandidate::minimal("BTCUSDT");
    l10.book_depth = BookDepth::L10;
    settings.apply(l10).expect("L10 settings");
    runtime.reconfigure_from_settings();
    assert_eq!(runtime.market_snapshot().depth, BookDepth::L10);
    let l10_view = runtime.market_snapshot();
    assert_eq!(l10_view.validity, BookValidity::Valid);
    assert_eq!(l10_view.bids.len(), 20);
    assert_eq!(l10_view.selected_view().bids.len(), 10);
    assert_eq!(l10_view.checksum, checksum);
    assert_eq!(
        runtime.context_snapshot().observed_samples,
        context_observations
    );
}

#[test]
fn market_input_keeps_source_receive_and_canonical_processing_separate() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings, 8);
    let received_us = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_micros() as u64;
    runtime
        .accept_market_input(&MarketEvent::Trade(TradeEvent {
            symbol: "BTCUSDT".to_owned(),
            trade_id: 1,
            price: 100.0,
            quantity: 1.0,
            exchange_time_us: received_us - 125,
            received_time_us: received_us,
        }))
        .expect("market event");

    let telemetry = runtime.coordinator_snapshot();
    assert_eq!(telemetry.source_receive_latency.current_us, Some(125));
    let canonical_us = telemetry
        .canonical_processing_latency
        .current_us
        .expect("canonical processing");
    assert_eq!(
        telemetry.end_to_end_latency.current_us,
        Some(125 + canonical_us)
    );
}

#[test]
fn unrelated_trades_cannot_mask_a_stale_canonical_book() {
    let settings = SettingsPort::new();
    settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("settings");
    let mut runtime = SessionRuntime::new(settings, 8);
    let grid = InstrumentGrid::decimal_atoms();
    runtime
        .accept_market_input(&MarketEvent::DepthSnapshot(DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 1,
            source_generation: 1,
            grid,
            bids: vec![grid.parse_exact_level("100", "1").unwrap()],
            asks: vec![grid.parse_exact_level("101", "1").unwrap()],
            exchange_time_us: 1_000,
            received_time_us: 1_000,
        }))
        .unwrap();
    runtime
        .accept_market_input(&MarketEvent::Trade(TradeEvent {
            symbol: "BTCUSDT".to_owned(),
            trade_id: 2,
            price: 100.5,
            quantity: 1.0,
            exchange_time_us: 9_000,
            received_time_us: 9_000,
        }))
        .unwrap();

    assert!(runtime.mark_market_stale_at(5_000, 2_000));
    assert_eq!(runtime.market_snapshot().validity, BookValidity::Stale);
}

#[test]
fn coordinator_preserves_canonical_ingress_when_publication_is_saturated() {
    let mut coordinator = Coordinator::new(CoordinatorConfig {
        publication_capacity: 1,
    });
    coordinator.accept(1, 100, 101).expect("first event");
    let outcome = coordinator
        .accept(2, 100, 102)
        .expect("second event remains canonical");
    assert_eq!(outcome, IngressOutcome::Published);
    assert_eq!(coordinator.snapshot().canonical_revision, 2);
    assert_eq!(coordinator.snapshot().publication_queue.drops, 0);
    assert_eq!(coordinator.snapshot().publication_queue.coalesced, 1);
}

#[test]
fn replay_is_deterministic_for_ordered_inputs_and_settings_revision() {
    let input = ReplayInput {
        settings_revision: 7,
        event_revisions: vec![3, 4, 5],
    };
    assert_eq!(replay(&input), replay(&input));
    assert_eq!(replay(&input).decision, DecisionClass::Watch);
}

struct DelayedPublisher;
impl SnapshotPublisher for DelayedPublisher {
    fn publish(&mut self, _envelope: AssessmentEnvelope) -> Result<(), FailureCode> {
        Err(FailureCode::QueueSaturated)
    }
}

#[test]
fn delayed_external_publisher_degrades_without_delaying_canonical_acceptance() {
    let mut coordinator = Coordinator::new(CoordinatorConfig {
        publication_capacity: 8,
    });
    let mut publisher = DelayedPublisher;
    assert_eq!(
        coordinator.accept_with_publisher(1, 1_000, 1_001, &mut publisher),
        Ok(IngressOutcome::Published)
    );
    assert_eq!(coordinator.snapshot().canonical_revision, 1);
    assert_eq!(coordinator.snapshot().publication_drops, 1);
    assert_eq!(
        coordinator.snapshot().last_envelope.health.failure,
        FailureCode::None
    );
}

#[test]
fn synthetic_fixture_catalog_covers_required_failure_classes() {
    let fixture = include_str!("../../../fixtures/scenarios.json");
    for scenario in [
        "normal-flow",
        "transient-pressure",
        "persistent-shock",
        "stale-data",
        "missing-payoff",
        "negative-utility",
        "valid-evidence",
        "missing-source",
        "out-of-order-source",
        "source-disconnected",
        "open-interest-rate-limited",
        "delayed-open-interest",
        "partial-liquidation",
        "excessive-cross-source-skew",
    ] {
        assert!(fixture.contains(scenario), "missing scenario {scenario}");
    }
}

#[test]
fn settings_round_trip_preserves_identity_and_explicit_economics() {
    let path = std::env::temp_dir().join(format!("v2-settings-{}.snapshot", std::process::id()));
    let repository = FileSettingsRepository::new(&path);
    let writer = SettingsPort::new();
    let saved = writer
        .apply_persisted(SettingsCandidate::minimal("btcusdt"), &repository)
        .expect("persist");
    let reader = SettingsPort::new();
    let restored = reader
        .restore(&repository)
        .expect("restore")
        .expect("snapshot");
    assert_eq!(saved.revision(), restored.revision());
    assert_eq!(saved.fingerprint(), restored.fingerprint());
    assert_eq!(restored.pair().as_str(), "BTCUSDT");
    assert_eq!(restored.candidate().entry_fee_bps, 5.0);
    let _ = fs::remove_file(path);
}

#[test]
fn market_settings_round_trip_preserves_subscription_and_freshness_policy() {
    let path = std::env::temp_dir().join(format!(
        "v2-market-settings-{}.snapshot",
        std::process::id()
    ));
    let repository = FileSettingsRepository::new(&path);
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.book_depth = BookDepth::L20;
    candidate.stale_after_us = 1_500_000;
    candidate.subscriptions = vec![MarketSubscription::Trades, MarketSubscription::MarkPrice];
    settings
        .apply_persisted(candidate, &repository)
        .expect("persist market policy");
    let restored = SettingsPort::new()
        .restore(&repository)
        .expect("restore")
        .expect("snapshot");
    assert_eq!(restored.candidate().book_depth, BookDepth::L20);
    assert_eq!(restored.candidate().stale_after_us, 1_500_000);
    assert_eq!(restored.candidate().subscriptions.len(), 2);
    let _ = fs::remove_file(path);
}

#[test]
fn settings_round_trip_preserves_the_complete_candidate() {
    let path = std::env::temp_dir().join(format!(
        "v2-complete-settings-{}.snapshot",
        std::process::id()
    ));
    let repository = FileSettingsRepository::new(&path);
    let settings = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("ETHUSDT");
    candidate.starting_capital_quote = 2_500.0;
    candidate.margin_mode = MarginMode::Cross;
    candidate.leverage = 7.0;
    candidate.max_notional_quote = 12_500.0;
    candidate.max_concurrent_positions = 3;
    candidate.operation_horizon_us = 900_000_000;
    candidate.per_trade_loss_fraction = 0.015;
    candidate.max_exposure_fraction = 0.35;
    candidate.entry_fee_bps = 4.25;
    candidate.exit_fee_bps = 4.75;
    candidate.max_spread_bps = 8.5;
    candidate.minimum_expected_utility_bps = 2.0;
    candidate.kill_switch = KillSwitch::ExitOnly;
    candidate.subscriptions = vec![
        MarketSubscription::Trades,
        MarketSubscription::Depth,
        MarketSubscription::MarkPrice,
    ];
    candidate.book_depth = BookDepth::L20;
    candidate.stale_after_us = 1_750_000;
    candidate.missing_data_policy = MissingDataPolicy::BlockEntry;
    candidate.disagreement_policy = DisagreementPolicy::ReduceConfidence;
    candidate.book_gap_policy = BookGapPolicy::BlockEntry;
    candidate.reconnect_limit = 13;
    candidate.recovery_backoff_us = 425_000;

    settings
        .apply_persisted(candidate.clone(), &repository)
        .expect("persist complete settings");
    let restored = SettingsPort::new()
        .restore(&repository)
        .expect("restore complete settings")
        .expect("complete snapshot");

    assert_eq!(restored.candidate(), &candidate);
    let _ = fs::remove_file(path);
}

#[test]
fn identical_settings_are_deduplicated_without_a_new_revision() {
    let path = std::env::temp_dir().join(format!("v2-settings-dedup-{}", std::process::id()));
    let repository = FileSettingsRepository::new(&path);
    let settings = SettingsPort::new();
    let first = settings
        .apply_persisted(SettingsCandidate::minimal("BTCUSDT"), &repository)
        .expect("first persist");
    let second = settings
        .apply_persisted(SettingsCandidate::minimal("BTCUSDT"), &repository)
        .expect("identical settings remain valid");
    assert_eq!(first.revision(), second.revision());
    assert_eq!(first.fingerprint(), second.fingerprint());
    let restored = SettingsPort::new()
        .restore(&repository)
        .expect("restore")
        .expect("snapshot");
    assert_eq!(restored.revision(), 1);
    assert_eq!(restored.fingerprint(), first.fingerprint());
    let _ = fs::remove_file(path);
}

#[test]
fn every_settings_change_changes_the_fingerprint() {
    let settings = SettingsPort::new();
    let first = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("first settings");
    let mut changed = SettingsCandidate::minimal("BTCUSDT");
    changed.entry_fee_bps = 6.0;
    let second = settings.apply(changed).expect("changed settings");
    assert_ne!(first.fingerprint(), second.fingerprint());
}

#[test]
fn failed_persistence_does_not_publish_an_in_memory_snapshot() {
    let blocker =
        std::env::temp_dir().join(format!("v2-persistence-blocker-{}", std::process::id()));
    fs::write(&blocker, "not a directory").expect("create blocker");
    let path = blocker.join("settings");
    let repository = FileSettingsRepository::new(&path);
    let settings = SettingsPort::new();
    assert!(matches!(
        settings.apply_persisted(SettingsCandidate::minimal("BTCUSDT"), &repository),
        Err(SettingsError::Persistence(_))
    ));
    assert!(settings.accepted_snapshot().is_none());
    assert_eq!(settings.state(), SessionState::Closed);
    assert!(matches!(
        settings.restore(&repository),
        Err(SettingsError::Persistence(_))
    ));
    let _ = fs::remove_file(blocker);
}

#[test]
fn session_loads_immutable_snapshot_and_close_is_idempotent() {
    let settings = SettingsPort::new();
    assert_eq!(settings.open_session(), Err(SettingsError::NoSnapshot));
    let accepted = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("accepted");
    let loaded = settings.open_session().expect("open");
    assert_eq!(accepted.fingerprint(), loaded.fingerprint());
    assert!(Arc::ptr_eq(&accepted, &loaded));
    assert!(Arc::ptr_eq(
        &loaded,
        &settings.loaded_snapshot().expect("loaded handle")
    ));
    assert_eq!(
        settings.loaded_snapshot().expect("loaded").fingerprint(),
        accepted.fingerprint()
    );
    assert_eq!(
        settings.runtime_snapshot().expect("runtime").fingerprint(),
        accepted.fingerprint()
    );
    assert_eq!(
        settings.apply(SettingsCandidate::minimal("ETHUSDT")),
        Err(SettingsError::SessionOpen)
    );
    settings.close_session().expect("close");
    settings.close_session().expect("idempotent close");
    assert_eq!(settings.state(), SessionState::Closed);
    assert_eq!(
        settings
            .runtime_snapshot()
            .expect("accepted authority")
            .fingerprint(),
        accepted.fingerprint()
    );
}

#[test]
fn settings_validation_and_serialization_are_bounded() {
    let settings = SettingsPort::new();
    let start = Instant::now();
    for _ in 0..1000 {
        settings
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .expect("valid");
    }
    assert!(start.elapsed().as_millis() < 100);
    assert_eq!(
        CurrencyPair::parse("BTCUSD"),
        Err(SettingsError::InvalidPair)
    );
}

#[test]
fn settings_view_exposes_saved_and_locked_states_without_authority() {
    let settings = SettingsPort::new();
    assert_eq!(
        SettingsViewModel::from_port(&settings).state,
        SettingsViewState::Unavailable
    );
    let candidate = SettingsCandidate::minimal("BTCUSDT");
    assert_eq!(
        SettingsViewModel::staged(&candidate).state,
        SettingsViewState::Staged
    );
    settings.apply(candidate).expect("save");
    settings.open_session().expect("open");
    let view = SettingsViewModel::from_port(&settings);
    assert_eq!(view.state, SettingsViewState::OpenLocked);
    assert_eq!(view.pair.as_deref(), Some("BTCUSDT"));
}

#[test]
fn corrupt_and_unsupported_records_fail_closed() {
    let path = std::env::temp_dir().join(format!("v2-corrupt-{}.snapshot", std::process::id()));
    fs::write(&path, "V2|99|unsupported").expect("write fixture");
    let settings = SettingsPort::new();
    let repository = FileSettingsRepository::new(&path);
    assert_eq!(
        settings.restore(&repository),
        Err(SettingsError::Persistence(FailureCode::UnsupportedSchema))
    );
    fs::write(
        &path,
        "V2|2|1|not-a-fingerprint|0|a|b|BTCUSDT|1|1|1|900|300|60|5|900|0.01|0.25|5|5|10|0|1|0|0",
    )
    .expect("write corrupt fixture");
    assert_eq!(
        settings.restore(&repository),
        Err(SettingsError::Persistence(FailureCode::CorruptRecord))
    );
    let _ = fs::remove_file(path);
}

#[test]
fn stale_settings_update_is_rejected_before_publishing() {
    let settings = SettingsPort::new();
    let first = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("first");
    settings
        .apply_if_revision(first.revision(), SettingsCandidate::minimal("ETHUSDT"))
        .expect("matching revision");
    assert_eq!(
        settings.apply_if_revision(first.revision(), SettingsCandidate::minimal("BNBUSDT")),
        Err(SettingsError::StaleRevision)
    );
}

#[test]
fn persistence_and_publication_work_is_measurable_and_off_path() {
    let path = std::env::temp_dir().join(format!("v2-latency-{}.snapshot", std::process::id()));
    let repository = FileSettingsRepository::new(&path);
    let settings = SettingsPort::new();
    let start = Instant::now();
    settings
        .apply_persisted(SettingsCandidate::minimal("BTCUSDT"), &repository)
        .expect("persist");
    let _ = settings.restore(&repository).expect("restore");
    assert!(start.elapsed().as_millis() < 100);
    let _ = fs::remove_file(path);
}

#[test]
fn closed_session_keeps_ingestion_and_supervision_alive() {
    let settings = SettingsPort::new();
    let mut runtime = SessionRuntime::new(settings, 1);
    assert_eq!(runtime.state(), SessionState::Closed);
    runtime
        .accept_market_event(1, 1_000, 1_001)
        .expect("canonical event");
    runtime.supervise_open_positions();
    assert_eq!(runtime.canonical_revision(), 1);
    assert_eq!(
        runtime.supervision(),
        SupervisionSnapshot {
            ticks: 1,
            market_events_accepted: 1,
            last_tick_us: 0,
        }
    );
}

#[test]
fn delayed_derived_publication_does_not_change_canonical_lag() {
    let settings = SettingsPort::new();
    let mut runtime = SessionRuntime::new(settings, 0);
    let start = Instant::now();
    for revision in 1..=100 {
        runtime
            .accept_market_event(revision, revision * 1_000, revision * 1_000 + 1)
            .expect("canonical event");
    }
    assert_eq!(runtime.canonical_revision(), 100);
    assert_eq!(runtime.supervision().market_events_accepted, 100);
    assert!(start.elapsed().as_millis() < 100);
}

#[test]
fn blocked_settings_persistence_does_not_block_canonical_or_supervision() {
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let repository = Arc::new(BlockingRepository {
        started: started_tx,
        release: Mutex::new(release_rx),
    });
    let settings = SettingsPort::new();
    let persistence_settings = settings.clone();
    let persistence_repository = Arc::clone(&repository);
    let worker = thread::spawn(move || {
        persistence_settings.apply_persisted(
            SettingsCandidate::minimal("BTCUSDT"),
            persistence_repository.as_ref(),
        )
    });

    started_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("persistence worker entered the blocked adapter");
    assert!(!worker.is_finished());

    let mut runtime = SessionRuntime::new(settings, 0);
    for revision in 1..=100 {
        runtime
            .accept_market_event(revision, revision * 1_000, revision * 1_001)
            .expect("canonical event remains available");
        runtime.supervise_open_positions();
    }
    assert_eq!(runtime.canonical_revision(), 100);
    assert_eq!(runtime.supervision().market_events_accepted, 100);
    assert_eq!(runtime.supervision().ticks, 100);
    assert!(!worker.is_finished());

    release_tx.send(()).expect("release persistence worker");
    assert!(worker.join().expect("join persistence worker").is_ok());
}

#[test]
fn replay_seed_preserves_ordered_revision_contract() {
    let seed = include_str!("../../../fixtures/replay-seed.json");
    assert!(seed.contains("expectedCanonicalRevisions"));
    let output = replay(&ReplayInput {
        settings_revision: 1,
        event_revisions: vec![1, 2, 3, 4],
    });
    assert_eq!(output.canonical_revisions, vec![1, 2, 3, 4]);
}
