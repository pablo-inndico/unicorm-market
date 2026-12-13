use super::*;
use ratatui::backend::TestBackend;
use v2_runtime_core::{
    BookValidity, EvidenceAuthority, EvidenceMetric, LatencyDistribution, LatencyReadiness,
    MarketPricePoint, MarketVisualLevel, MeasurementUnit,
};

fn ready_latency(current_us: u64) -> LatencyDistribution {
    LatencyDistribution {
        current_us: Some(current_us),
        count: 42,
        capacity: 128,
        p50_us: Some(80),
        p95_us: Some(120),
        p99_us: Some(150),
        max_us: Some(175),
        readiness: LatencyReadiness::Ready,
        rejected_samples: 0,
    }
}

#[test]
fn memory_recording_policy_is_visible_in_wide_and_compact_settings() {
    for (width, height) in [(180, 48), (90, 30)] {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = offline_app(2);
        app.snapshot.settings_state = "SAVED".into();
        app.snapshot.recorder_reason = "OFF by applied Settings".into();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            rendered.contains("OFF by applied Settings"),
            "policy missing at {width}x{height}"
        );
        assert!(
            rendered.contains("m memory-only"),
            "control missing at {width}x{height}"
        );
    }
}

fn offline_app(selected_panel: usize) -> App {
    App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: crate::tui::book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        policy: Err("not queried".into()),
        top_account_policy: Err("not queried".into()),
        top_position_policy: Err("not queried".into()),
        snapshot: offline_snapshot("runtime unavailable".to_owned()),
        focus: Focus::Main,
        selected_panel,
        status: "ready".to_owned(),
        receipt: receipt::ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: source_controls::SourceControls::default(),
        quit: false,
    }
}

fn market_app(validity: BookValidity, width_status: &str) -> App {
    let mut snapshot = offline_snapshot(width_status.to_owned());
    snapshot.settings_state = "SAVED".to_owned();
    snapshot.market_state = validity.to_string();
    snapshot.market_source = "binance-public-futures".to_owned();
    snapshot.market_reason = if validity == BookValidity::Valid {
        "book valid".to_owned()
    } else {
        "book gap detected; recovery active".to_owned()
    };
    snapshot.market_visual.book_validity = validity;
    snapshot.market_visual.source = snapshot.market_source.clone();
    snapshot.market_visual.reason = snapshot.market_reason.clone();
    snapshot.market_visual.source_age_us = 25_000;
    snapshot.market_visual.last_sequence = 42;
    snapshot.market_visual.last_trade_price = Some(100.5);
    snapshot.market_visual.mark_price = Some(100.4);
    snapshot.market_visual.mid_price = Some(100.25);
    snapshot.market_visual.microprice = Some(100.30);
    snapshot.market_visual.price_change_bps = Some(50.0);
    snapshot.market_visual.spread_bps = Some(49.87);
    snapshot.market_visual.depth_imbalance = Some(0.25);
    snapshot.market_visual.realized_volatility_bps = Some(7.5);
    snapshot.market_visual.bids = vec![MarketVisualLevel {
        price: 100.0,
        quantity: 2.0,
        cumulative_quote: 200.0,
    }];
    snapshot.market_visual.asks = vec![MarketVisualLevel {
        price: 100.5,
        quantity: 1.0,
        cumulative_quote: 100.5,
    }];
    snapshot.retained_bid_levels = 1;
    snapshot.retained_ask_levels = 1;
    snapshot.bid_view_coverage_bps = 2_000;
    snapshot.ask_view_coverage_bps = 2_000;
    snapshot.market_visual.price_series = vec![
        MarketPricePoint {
            timestamp_us: 1_000_000,
            price: 100.0,
        },
        MarketPricePoint {
            timestamp_us: 2_000_000,
            price: 100.5,
        },
    ];
    App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: crate::tui::book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        policy: Err("not queried".into()),
        top_account_policy: Err("not queried".into()),
        top_position_policy: Err("not queried".into()),
        snapshot,
        focus: Focus::Main,
        selected_panel: 1,
        status: width_status.to_owned(),
        receipt: receipt::ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: source_controls::SourceControls::default(),
        quit: false,
    }
}

fn rendered_rows(terminal: &Terminal<TestBackend>, width: usize) -> Vec<String> {
    terminal
        .backend()
        .buffer()
        .content()
        .chunks(width)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

fn column_of(row: &str, value: &str) -> Option<usize> {
    row.find(value)
        .map(|byte_index| row[..byte_index].chars().count())
}

fn columns_of(row: &str, value: &str) -> Vec<usize> {
    row.match_indices(value)
        .map(|(byte_index, _)| row[..byte_index].chars().count())
        .collect()
}

#[test]
fn operator_guidance_exposes_the_minimal_control_boundary() {
    let mut overview = offline_app(0);
    overview.handle_key(KeyCode::Char('?'));
    assert!(overview.status.contains("o open"));
    assert!(overview.status.contains("x close"));

    let mut settings = offline_app(2);
    settings.handle_key(KeyCode::Char('?'));
    assert!(settings.status.contains("Ctrl+P market feed"));
    assert!(settings.status.contains("a apply"));
}

#[test]
fn runtime_rejection_is_preserved_as_operator_status() {
    assert_eq!(
        decode_runtime_response("ERROR|settings locked while OPEN"),
        Err("settings locked while OPEN".to_owned())
    );
}

#[test]
fn dashboard_renders_without_runtime_or_real_terminal() {
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let app = offline_app(0);
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("V2 MARKET INTELLIGENCE WORKSTATION"));
    assert!(rendered.contains("Session authority"));
    assert!(rendered.contains("Market readiness"));
    assert!(rendered.contains("Pipeline readiness"));
    assert!(rendered.contains("Operator guidance"));
    assert!(rendered.contains("OFFLINE"));
    assert!(rendered.contains("Market data"));
}

#[test]
fn overview_compact_layout_preserves_authority_and_next_action() {
    let backend = TestBackend::new(78, 26);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, &offline_app(0)))
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Overview · compact"));
    assert!(rendered.contains("Session"));
    assert!(rendered.contains("Market"));
    assert!(rendered.contains("Next action"));
}

#[test]
fn runtime_health_workspace_unifies_lag_and_queues_without_duplication() {
    let backend = TestBackend::new(160, 48);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut snapshot = offline_snapshot("runtime alive; operator detached safely".to_owned());
    snapshot.settings_state = "UNAVAILABLE".to_owned();
    snapshot.ingress_lag_us = 125;
    snapshot.canonical_lag_us = 250;
    snapshot.source_receive_latency = ready_latency(125);
    snapshot.canonical_processing_latency = ready_latency(250);
    snapshot.publication_queue = QueueSnapshot {
        capacity: 1,
        depth: 1,
        high_water_mark: 1,
        drops: 0,
        coalesced: 0,
        oldest_age_us: 12,
    };
    let app = App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        policy: Err("not queried".into()),
        top_account_policy: Err("not queried".into()),
        top_position_policy: Err("not queried".into()),
        snapshot,
        focus: Focus::Main,
        selected_panel: 3,
        status: "runtime snapshot".to_owned(),
        receipt: receipt::ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: source_controls::SourceControls::default(),
        quit: false,
    };
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Critical path"));
    assert!(rendered.contains("Latency distribution"));
    assert!(rendered.contains("Bounded downstream queues"));
    assert!(rendered.contains("Publication"));
    assert!(rendered.contains("Evidence"));
    assert!(rendered.contains("Recorder"));
    assert!(rendered.contains("Futures public"));
    assert!(rendered.contains("Futures market"));
    assert!(rendered.contains("Spot receive"));
    assert!(rendered.contains("OI request headers"));
    assert!(rendered.contains("Local queue/work"));
    assert!(rendered.contains("Dataset recorder"));
    assert!(rendered.contains("NO_SAMPLES"));
    assert!(rendered.contains("SATURATED"));
    assert!(rendered.contains("RUNTIME ATTACHED"));
    assert!(!rendered.contains("RUNTIME UNAVAILABLE"));
    assert!(!rendered.contains("Queues & lag"));
    assert_eq!(rendered.matches("Source age at recv").count(), 1);
}

#[test]
fn runtime_health_marks_absent_latency_instead_of_inventing_zero() {
    let snapshot = offline_snapshot("runtime alive; operator detached safely".to_owned());
    let rendered = crate::runtime_health_latency::compact_latency_lines(&snapshot)
        .into_iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("NO_SAMPLES"));
    assert!(rendered.contains('—'));
}

#[test]
fn compact_runtime_health_keeps_critical_latency_and_queue_state_visible() {
    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(3);
    app.snapshot.settings_state = "SAVED".to_owned();
    app.snapshot.status = "runtime alive; operator detached safely".to_owned();
    app.snapshot.persistence_queue = QueueSnapshot {
        capacity: 4,
        depth: 4,
        high_water_mark: 4,
        drops: 2,
        coalesced: 0,
        oldest_age_us: 500,
    };
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Runtime health · compact"));
    assert!(rendered.contains("Critical path"));
    assert!(rendered.contains("Latency us"));
    assert!(rendered.contains("Persistence"));
    assert!(rendered.contains("OI source"));
    assert!(rendered.contains("Recorder"));
    assert!(rendered.contains("SATURATED"));
    assert!(rendered.contains("NO_SAMPLES"));
    assert!(rendered.contains("supervise"));
}

#[test]
fn merged_navigation_uses_five_panels_and_keeps_audit_on_key_five() {
    let mut app = offline_app(0);
    app.handle_key(KeyCode::Char('5'));
    assert_eq!(app.selected_panel, 4);
    assert_eq!(panel_name(app.selected_panel), "Audit / replay");
    assert!(app.action_hint().starts_with("Audit / replay:"));
}

#[test]
fn settings_panel_exposes_context_evidence_and_unavailable_authority() {
    let backend = TestBackend::new(160, 44);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut snapshot = offline_snapshot("runtime snapshot".to_owned());
    snapshot.context_readiness = "WARMING · fast 9000bps / slow 333bps".to_owned();
    snapshot.fast_coverage_bps = 9_000;
    snapshot.slow_coverage_bps = 333;
    snapshot.signal_life_us = 12_000_000;
    snapshot.candidate_observations = 3;
    snapshot.barrier_status = "UNAVAILABLE".to_owned();
    snapshot.payoff_status = "UNAVAILABLE".to_owned();
    let app = App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        policy: Err("not queried".into()),
        top_account_policy: Err("not queried".into()),
        top_position_policy: Err("not queried".into()),
        snapshot,
        focus: Focus::Main,
        selected_panel: 2,
        status: "runtime snapshot".to_owned(),
        receipt: receipt::ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: source_controls::SourceControls::default(),
        quit: false,
    };
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Operation & context"));
    assert!(rendered.contains("Coverage"));
    assert!(rendered.contains("barriers UNAVAILABLE"));
}

#[test]
fn settings_distinguishes_selected_depth_from_runtime_applied_depth() {
    let backend = TestBackend::new(160, 44);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(2);
    app.snapshot.book_depth = "L20".to_owned();
    app.snapshot.applied_book_depth = "L5".to_owned();
    app.snapshot.settings_sync_state = "PENDING APPLY".to_owned();
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("L20"));
    assert!(rendered.contains("L5"));
    assert!(rendered.contains("PENDING APPLY"));
}

#[test]
fn settings_exposes_full_selected_saved_and_runtime_authority() {
    let backend = TestBackend::new(180, 44);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(2);
    app.snapshot.settings_state = "SAVED".to_owned();
    app.snapshot.settings_sync_state = "PENDING APPLY".to_owned();
    app.snapshot.leverage = 5.0;
    app.snapshot.applied_leverage = 3.0;
    app.snapshot.revision = Some(7);
    app.snapshot.fingerprint = Some(77);
    app.snapshot.applied_revision = Some(6);
    app.snapshot.applied_fingerprint = Some(66);
    app.snapshot.subscriptions = "trades,depth,mark-price".to_owned();
    app.snapshot.applied_subscriptions = "trades,depth".to_owned();

    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();

    assert!(rendered.contains("5.0x"));
    assert!(rendered.contains("3.0x"));
    assert!(rendered.contains("SAVED"));
    assert!(rendered.contains("revision 7"));
    assert!(rendered.contains("revision 6"));
    assert!(rendered.contains("PENDING APPLY"));
    assert!(rendered.contains("Risk/Execution limits"));
}

#[test]
fn settings_uses_grouped_workspaces_and_stable_authority_columns() {
    let backend = TestBackend::new(180, 48);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(2);
    app.snapshot.settings_state = "SAVED".to_owned();
    app.snapshot.settings_sync_state = "PENDING APPLY".to_owned();
    app.snapshot.revision = Some(7);
    app.snapshot.applied_revision = Some(6);
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Lifecycle & identity"));
    assert!(rendered.contains("Market input"));
    assert!(rendered.contains("Operation & context"));
    assert!(rendered.contains("Costs & policy"));
    assert!(rendered.contains("SELECTED"));
    assert!(rendered.contains("RUNTIME"));
    assert!(rendered.contains("Operator controls"));
    assert!(rendered.contains("Ctrl+P enables/disables while CLOSED"));
    assert!(rendered.contains("NOT STARTED · Ctrl+P enables while CLOSED"));
}

#[test]
fn settings_comparison_headers_share_exact_columns_with_values() {
    const WIDTH: usize = 180;
    let backend = TestBackend::new(WIDTH as u16, 48);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(2);
    app.snapshot.settings_state = "SAVED".to_owned();
    app.snapshot.pair = "BTCUSDT".to_owned();
    app.snapshot.applied_pair = "ETHUSDT".to_owned();
    app.snapshot.book_depth = "L20".to_owned();
    app.snapshot.applied_book_depth = "L5".to_owned();
    app.snapshot.leverage = 5.0;
    app.snapshot.applied_leverage = 3.0;
    app.snapshot.revision = Some(7);
    app.snapshot.applied_revision = Some(6);
    terminal.draw(|frame| draw(frame, &app)).expect("render");

    let rows = rendered_rows(&terminal, WIDTH);
    let comparison_header = rows
        .iter()
        .find(|row| row.matches("SELECTED").count() == 2)
        .expect("market and operation headers");
    let value_row = rows
        .iter()
        .find(|row| row.contains("BTCUSDT") && row.contains("5.0x"))
        .expect("pair and leverage values");
    let selected_columns = columns_of(comparison_header, "SELECTED");
    let runtime_columns = columns_of(comparison_header, "RUNTIME");

    assert_eq!(
        column_of(value_row, "BTCUSDT"),
        Some(selected_columns[0]),
        "header={comparison_header:?}\nvalues={value_row:?}"
    );
    assert_eq!(column_of(value_row, "ETHUSDT"), Some(runtime_columns[0]));
    assert_eq!(column_of(value_row, "5.0x"), Some(selected_columns[1]));
    assert_eq!(column_of(value_row, "3.0x"), Some(runtime_columns[1]));
    assert!(!value_row.to_lowercase().contains("selected"));
    assert!(!value_row.to_lowercase().contains("runtime"));

    let identity_header = rows
        .iter()
        .find(|row| row.contains("SAVED") && row.contains("RUNTIME"))
        .expect("identity authority header");
    let identity_values = rows
        .iter()
        .find(|row| row.contains("revision 7") && row.contains("revision 6"))
        .expect("identity values");
    assert_eq!(
        column_of(identity_values, "revision 7"),
        column_of(identity_header, "SAVED")
    );
    assert_eq!(
        column_of(identity_values, "revision 6"),
        column_of(identity_header, "RUNTIME"),
        "header={identity_header:?}\nvalues={identity_values:?}"
    );
}

#[test]
fn settings_compact_layout_keeps_sync_and_editability_visible() {
    let backend = TestBackend::new(78, 27);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(2);
    app.snapshot.settings_state = "SAVED".to_owned();
    app.snapshot.settings_sync_state = "PENDING APPLY".to_owned();
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Settings · compact"));
    assert!(rendered.contains("PENDING APPLY"));
    assert!(rendered.contains("Next action"));
    assert!(rendered.contains("Ctrl+P feed"));
}

#[test]
fn market_workspace_prioritizes_book_and_context_without_observed_chart() {
    let backend = TestBackend::new(160, 48);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, &market_app(BookValidity::Valid, "live")))
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Last trade"));
    assert!(rendered.contains("+50.00 bps / 120.00s"));
    assert!(!rendered.contains("Observed price"));
    assert!(!rendered.contains("not a prediction"));
    assert!(rendered.contains("Canonical L1000"));
    assert!(rendered.contains("Microprice"));
    assert!(rendered.contains("binance-public-futures"));
    assert!(rendered.contains("view L5"));
    let rows = rendered_rows(&terminal, 160);
    assert!(rows
        .iter()
        .any(|row| row.contains("Canonical L1000") && row.contains("Context & freshness")));
}

#[test]
fn market_workspace_exposes_runtime_evidence_without_directional_signal() {
    let backend = TestBackend::new(180, 52);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = market_app(BookValidity::Valid, "live evidence");
    app.snapshot.evidence.executed_flow.authority = EvidenceAuthority::Authoritative;
    app.snapshot.evidence.executed_flow.metrics = vec![EvidenceMetric {
        name: "signed_quote_notional".to_owned(),
        value: Some(250.0),
        unit: MeasurementUnit::QuoteAmount,
    }];
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Executed flow"));
    assert!(rendered.contains("Liquidity"));
    assert!(rendered.contains("Derivatives / forced"));
    assert!(rendered.contains("Spot / perpetual"));
    assert!(rendered.contains("quote"));
    assert!(rendered.contains("UNAVAILABLE"));
    assert!(!rendered.contains("LONG"));
    assert!(!rendered.contains("SHORT"));
}

#[test]
fn compact_market_evidence_shows_the_runtime_unavailable_reason() {
    let backend = TestBackend::new(82, 10);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut snapshot = offline_snapshot("compact evidence".to_owned());
    snapshot.evidence.executed_flow.limitation = "no futures aggressor trades".to_owned();
    terminal
        .draw(|frame| {
            let area = frame.area();
            crate::evidence_view::draw_market_evidence(frame, area, &snapshot);
        })
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("no futures aggressor trades"));
}

#[test]
fn compact_market_evidence_uses_the_runtime_unit_label() {
    let backend = TestBackend::new(82, 10);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut snapshot = offline_snapshot("compact evidence".to_owned());
    snapshot.evidence.executed_flow.authority = EvidenceAuthority::Authoritative;
    snapshot.evidence.executed_flow.metrics = vec![EvidenceMetric {
        name: "buy_sell_imbalance".to_owned(),
        value: Some(0.25),
        unit: MeasurementUnit::Ratio,
    }];
    terminal
        .draw(|frame| {
            let area = frame.area();
            crate::evidence_view::draw_market_evidence(frame, area, &snapshot);
        })
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("ratio"));
}

#[test]
fn evidence_authority_matrix_is_visible_and_column_aligned_in_normal_and_compact_views() {
    let mut snapshot = offline_snapshot("authority matrix".to_owned());
    let cases = [
        (EvidenceAuthority::Authoritative, "ACTIVE"),
        (EvidenceAuthority::Warming, "WARMING"),
        (EvidenceAuthority::Partial, "PARTIAL"),
        (EvidenceAuthority::Stale, "STALE"),
    ];
    for ((family, _), (authority, _)) in [
        (&mut snapshot.evidence.executed_flow, "Flow"),
        (&mut snapshot.evidence.liquidity, "Liquidity"),
        (&mut snapshot.evidence.derivatives, "Derivatives"),
        (&mut snapshot.evidence.spot_perpetual, "Spot/perp"),
    ]
    .into_iter()
    .zip(cases)
    {
        family.authority = authority;
        family.limitation = "measured authority reason".to_owned();
    }

    let normal_backend = TestBackend::new(140, 24);
    let mut normal = Terminal::new(normal_backend).expect("normal terminal");
    normal
        .draw(|frame| {
            crate::evidence_view::draw_market_evidence(frame, frame.area(), &snapshot);
        })
        .expect("normal render");
    let normal_text = normal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    for (_, label) in cases {
        assert!(normal_text.contains(label));
    }

    let compact_backend = TestBackend::new(90, 10);
    let mut compact = Terminal::new(compact_backend).expect("compact terminal");
    compact
        .draw(|frame| {
            crate::evidence_view::draw_market_evidence(frame, frame.area(), &snapshot);
        })
        .expect("compact render");
    let rows = rendered_rows(&compact, 90);
    let status_columns = ["ACTIVE", "WARMING", "PARTIAL", "STALE"]
        .into_iter()
        .map(|label| {
            let row = rows
                .iter()
                .find(|row| row.contains(label))
                .expect("status row");
            column_of(row, label).expect("status column")
        })
        .collect::<Vec<_>>();
    assert!(status_columns.windows(2).all(|pair| pair[0] == pair[1]));
}

#[test]
fn legacy_wire_and_detach_reattach_snapshots_render_without_inventing_authority() {
    let current = offline_snapshot("runtime attached".to_owned());
    let wire = v2_runtime_core::encode_operator_snapshot(&current);
    let legacy_wire = wire.split('|').take(137).collect::<Vec<_>>().join("|");
    let legacy = v2_runtime_core::decode_operator_snapshot(&legacy_wire).expect("legacy wire");
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = offline_app(0);
    app.snapshot = legacy;
    terminal
        .draw(|frame| draw(frame, &app))
        .expect("legacy render");
    let legacy_text = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(legacy_text.contains("UNAVAILABLE"));

    app.snapshot = offline_snapshot("runtime alive; operator detached safely".to_owned());
    terminal
        .draw(|frame| draw(frame, &app))
        .expect("detached render");
    app.snapshot = current;
    terminal
        .draw(|frame| draw(frame, &app))
        .expect("reattached render");
    let reattached = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(reattached.contains("RUNTIME ATTACHED"));
}

#[test]
fn market_workspace_labels_gap_values_non_authoritative() {
    let backend = TestBackend::new(160, 36);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, &market_app(BookValidity::GapDetected, "gap")))
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("GAP_DETECTED"));
    assert!(rendered.contains("LAST KNOWN · NON-AUTHORITATIVE"));
    assert!(rendered.contains("recovery active"));
}

#[test]
fn deep_book_keeps_both_sides_visible_and_reports_received_vs_shown_rows() {
    let backend = TestBackend::new(160, 36);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut app = market_app(BookValidity::Valid, "deep book");
    app.snapshot.book_depth = "L20".to_owned();
    app.snapshot.applied_book_depth = "L20".to_owned();
    app.snapshot.market_visual.bids = (0..20)
        .map(|index| MarketVisualLevel {
            price: 100.0 - f64::from(index),
            quantity: 1.0,
            cumulative_quote: f64::from(index + 1) * 100.0,
        })
        .collect();
    app.snapshot.market_visual.asks = (0..20)
        .map(|index| MarketVisualLevel {
            price: 101.0 + f64::from(index),
            quantity: 1.0,
            cumulative_quote: f64::from(index + 1) * 101.0,
        })
        .collect();
    app.snapshot.retained_bid_levels = 20;
    app.snapshot.retained_ask_levels = 20;
    app.snapshot.bid_view_coverage_bps = 10_000;
    app.snapshot.ask_view_coverage_bps = 10_000;
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("B20/A20"));
    assert!(rendered.contains("ASK"));
    assert!(rendered.contains("BID"));
}

#[test]
fn narrow_market_workspace_is_deterministic_and_keeps_validity_visible() {
    let backend = TestBackend::new(72, 26);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, &market_app(BookValidity::Valid, "narrow")))
        .expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Market · compact"));
    assert!(rendered.contains("VALID"));
    assert!(rendered.contains("Last"));
}

#[test]
fn unavailable_market_workspace_never_invents_prices_or_book_levels() {
    let backend = TestBackend::new(120, 36);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let app = offline_app(1);
    terminal.draw(|frame| draw(frame, &app)).expect("render");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("UNAVAILABLE"));
    assert!(!rendered.contains("Observed price"));
    assert!(rendered.contains("No runtime book levels available"));
    assert!(rendered.contains("LAST KNOWN · NON-AUTHORITATIVE"));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn observation_appendix_decodes_into_snapshot_only_family_rows() {
    let payload = "1,1,7,99,1005;f,1,1,77,4,0,1000,2,8,0,4,0,0,0,5,10,0,2,6,3,7,4,8,0,2,0,1,4,1.1";
    let appendix = format!(
        "obs1:{}:{}",
        payload.len(),
        payload
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let decoded = crate::observation_view::decode_operator_appendix(&appendix)
        .expect("valid typed observation appendix");
    assert_eq!(decoded.settings_revision, 7);
    assert_eq!(decoded.settings_fingerprint, 99);
    assert_eq!(decoded.families.len(), 1);
    assert_eq!(
        decoded.families[0].family,
        v2_market_observation::ObservationFamily::ExecutedTrade
    );
    assert_eq!(decoded.families[0].observed, 4);
    assert_eq!(decoded.families[0].queue_high_water, 4);
    assert_eq!(decoded.families[0].queue_age_max_us, 6);
    assert_eq!(decoded.families[0].recorder_records, 4);
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn observation_appendix_decodes_trade_source_coverage_and_runtime_metrics() {
    let payload = concat!(
        "1,1,7,99,1005;",
        "f,1,3,77,8,0,1000,2,8,0,4,0,0,0,5,10,0,2,6,3,7,4,8,0,2,0,1,4,1;",
        "s,1,1,2,BTCUSDT,1,2,3,7,99;",
        "c,1,8,8;",
        "m,9,7,base,120000000,1,4607182418800017408,1000,5,2;",
        "m,1,1,fraction,120000000,1,4602678819172646912,1000,5,2"
    );
    let appendix = format!(
        "obs1:{}:{}",
        payload.len(),
        payload
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let decoded = crate::observation_view::decode_operator_appendix(&appendix).unwrap();
    assert_eq!(decoded.sources.len(), 1);
    assert_eq!(decoded.sources[0].pair, "BTCUSDT");
    assert_eq!(decoded.sources[0].source_generation, 3);
    assert_eq!(decoded.coverage.len(), 1);
    assert_eq!(
        (decoded.coverage[0].complete, decoded.coverage[0].retained),
        (8, 8)
    );
    assert_eq!(decoded.metrics.len(), 2);
    assert_eq!(decoded.metrics[0].value(), Some(1.0));
    assert_eq!(decoded.metrics[1].value(), Some(0.5));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn audit_panel_renders_trade_identity_coverage_and_runtime_owned_metrics() {
    let payload = concat!(
        "1,1,7,99,1005;",
        "f,1,3,77,8,0,1000,2,8,0,4,0,0,0,5,10,0,2,6,3,7,4,8,0,2,0,1,4,1;",
        "s,1,1,2,BTCUSDT,1,2,3,7,99;",
        "c,1,8,8;",
        "m,9,7,base,120000000,1,4607182418800017408,1000,5,2;",
        "m,1,1,fraction,120000000,1,4602678819172646912,1000,5,2"
    );
    let mut app = offline_app(4);
    app.snapshot.observation_appendix = Some(format!(
        "obs1:{}:{}",
        payload.len(),
        payload
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    ));
    let backend = TestBackend::new(150, 42);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(rendered.contains("Executed source"));
    assert!(rendered.contains("Non-RPI coverage"));
    assert!(rendered.contains("RPI executed quantity"));
    assert!(rendered.contains("RPI executed share"));
}

#[cfg(feature = "roadmap-5e")]
#[test]
fn compact_audit_panel_keeps_source_coverage_metric_age_and_limitation_visible() {
    let payload = concat!(
        "1,1,7,99,1005;",
        "f,1,3,77,8,0,1000,2,8,0,4,0,0,0,5,10,0,2,6,3,7,4,8,0,2,0,1,4,1;",
        "s,1,1,2,BTCUSDT,1,2,3,7,99;",
        "c,1,8,8;",
        "m,9,7,base,120000000,1,4607182418800017408,1000,5,2.1;",
        "m,1,1,fraction,120000000,1,4602678819172646912,1000,5,2.1"
    );
    let mut app = offline_app(4);
    app.snapshot.observation_appendix = Some(format!(
        "obs1:{}:{}",
        payload.len(),
        payload
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    ));
    let backend = TestBackend::new(100, 42);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();

    assert!(rendered.contains("Source USD-M BTCUSDT gen=3"));
    assert!(rendered.contains("Coverage non-RPI 8/8"));
    assert!(rendered.contains("RPI quantity"));
    assert!(rendered.contains("1.00000000 base"));
    assert!(rendered.contains("RPI share"));
    assert!(rendered.contains("0.50000000 fraction"));
    assert!(rendered.matches("age=5 lim=1").count() >= 2);
}

#[cfg(not(feature = "roadmap-5e"))]
#[test]
fn console_without_observation_support_rejects_an_enabled_runtime_appendix() {
    let snapshot = offline_snapshot("test".to_owned());
    let mut wire = v2_runtime_core::encode_operator_snapshot(&snapshot);
    wire.push_str("|obs1:0:");
    assert_eq!(
        super::decode_runtime_response(&wire),
        Err("runtime observation appendix requires a roadmap-5e console".to_owned())
    );
}
