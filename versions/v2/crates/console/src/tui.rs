use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, MouseButton,
        MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
};
use std::{
    io::{self, BufRead, BufReader, Write, stdout},
    time::Duration,
};
use v2_runtime_core::{
    EvidenceSnapshot, INTERNAL_MEASUREMENT_SCHEMA_VERSION, LatencyDistribution, LatencySummary,
    MarketVisualSnapshot, OperatorCommand, OperatorPort, OperatorSnapshot, QueueSnapshot,
    SessionState, decode_operator_snapshot,
};

#[cfg(feature = "roadmap-5e")]
use crate::observation_view::draw_observation_view;
pub(crate) use crate::tui_status::runtime_is_attached;
use crate::{
    market_view::draw_market_workspace,
    operator_control::{ControlResolution, DECISION_PANEL, action_hint, classify_key, panel_name},
    overview_view::draw_overview_workspace,
    runtime_health_view::draw_runtime_health_workspace,
    tui_status::{snapshot_is_live, status_span},
};
#[cfg(feature = "roadmap-6-analysis")]
mod book_controls;
mod client;
mod decision_controls;
mod exchange;
#[cfg(feature = "roadmap-6-analysis")]
mod learning_controls;
mod mio_connection;
mod positioning_policy;
mod receipt;
mod source_controls;
mod source_controls_view;
mod top_account_policy;
mod top_position_policy;
use client::UnixOperatorClient;
use receipt::ReadReceipt;

fn decode_runtime_response(value: &str) -> Result<OperatorSnapshot, String> {
    #[cfg(not(feature = "roadmap-5e"))]
    if value
        .rsplit_once('|')
        .is_some_and(|(_, appendix)| appendix.starts_with("obs1:"))
    {
        return Err("runtime observation appendix requires a roadmap-5e console".to_owned());
    }
    decode_operator_snapshot(value)
}

fn offline_snapshot(status: String) -> OperatorSnapshot {
    OperatorSnapshot {
        operator_schema_version: 3,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        session: SessionState::Closed,
        settings_state: "UNAVAILABLE".to_owned(),
        settings_sync_state: "UNAVAILABLE".to_owned(),
        pair: "BTCUSDT".to_owned(),
        leverage: 1.0,
        applied_leverage: 1.0,
        capital_quote: 0.0,
        operation_horizon_us: 600_000_000,
        fast_context_window_us: 120_000_000,
        slow_context_window_us: 3_600_000_000,
        context_policy_version: "context-policy-v1".to_owned(),
        context_readiness: "UNAVAILABLE · runtime unavailable".to_owned(),
        fast_coverage_bps: 0,
        slow_coverage_bps: 0,
        signal_life_us: 0,
        candidate_observations: 0,
        net_value_observations: 0,
        barrier_status: "UNAVAILABLE".to_owned(),
        payoff_status: "UNAVAILABLE".to_owned(),
        explicit_cost_bps: 0.0,
        uncertainty_bps: 0.0,
        conservative_cost_bps: 0.0,
        entry_fee_bps: 0.0,
        exit_fee_bps: 0.0,
        revision: None,
        fingerprint: None,
        applied_revision: None,
        applied_fingerprint: None,
        ticks: 0,
        supervision_age_us: 0,
        canonical_revision: 0,
        ingress_lag_us: 0,
        canonical_lag_us: 0,
        publication_queue: empty_queue(),
        persistence_queue: empty_queue(),
        diagnostics_queue: empty_queue(),
        ingress_latency: empty_latency(),
        canonical_latency: empty_latency(),
        source_receive_latency: LatencyDistribution::default(),
        canonical_processing_latency: LatencyDistribution::default(),
        end_to_end_latency: LatencyDistribution::default(),
        deadline_misses: 0,
        market_state: "UNAVAILABLE".to_owned(),
        market_source: "not started".to_owned(),
        market_last_event_age_us: 0,
        market_last_sequence: 0,
        market_events: 0,
        market_gaps: 0,
        market_reason: "runtime unavailable".to_owned(),
        market_source_generation: 0,
        market_first_update_id: 0,
        market_previous_final_update_id: None,
        canonical_depth_limit: 1_000,
        retained_bid_levels: 0,
        retained_ask_levels: 0,
        bid_view_coverage_bps: 0,
        ask_view_coverage_bps: 0,
        market_checksum: 0,
        instrument_grid_version: 0,
        deep_refresh_required: false,
        market_loss_boundaries: 0,
        market_recovery_age_us: 0,
        market_recovery_cause: "runtime unavailable".to_owned(),
        context_cadence_us: 5_000_000,
        context_expected_samples: 0,
        context_observed_samples: 0,
        context_missing_samples: 0,
        context_late_samples: 0,
        context_last_tick_us: 0,
        futures_market_state: "UNAVAILABLE".to_owned(),
        futures_market_source: "not started".to_owned(),
        futures_market_last_event_age_us: 0,
        futures_market_events: 0,
        futures_market_reason: "runtime unavailable".to_owned(),
        book_depth: "L5".to_owned(),
        applied_pair: "BTCUSDT".to_owned(),
        applied_book_depth: "L5".to_owned(),
        subscriptions: "trades,depth".to_owned(),
        applied_subscriptions: "trades,depth".to_owned(),
        funding_policy_sampler_enabled: false,
        applied_funding_policy_sampler_enabled: false,
        provider_basis_sampler_enabled: false,
        applied_provider_basis_sampler_enabled: false,
        funding_policy_poll_us: 300_000_000,
        applied_funding_policy_poll_us: 300_000_000,
        funding_policy_stale_after_us: 900_000_000,
        applied_funding_policy_stale_after_us: 900_000_000,
        provider_basis_poll_us: 60_000_000,
        applied_provider_basis_poll_us: 60_000_000,
        provider_basis_stale_after_us: 600_000_000,
        applied_provider_basis_stale_after_us: 600_000_000,
        market_visual: MarketVisualSnapshot::unavailable(120_000_000),
        evidence: EvidenceSnapshot::unavailable(),
        evidence_queue: empty_queue(),
        evidence_processing: empty_latency(),
        evidence_processing_latency: LatencyDistribution::default(),
        spot_state: "UNAVAILABLE".to_owned(),
        spot_source: "not started".to_owned(),
        spot_last_event_age_us: 0,
        spot_events: 0,
        spot_receive_latency: LatencyDistribution::default(),
        open_interest_state: "UNAVAILABLE".to_owned(),
        open_interest_samples: 0,
        open_interest_drops: 0,
        open_interest_rate_limits: 0,
        open_interest_backoff_us: 0,
        open_interest_reason: "runtime unavailable".to_owned(),
        open_interest_queue: empty_queue(),
        open_interest_request_latency: LatencyDistribution::default(),
        recorder_queue: empty_queue(),
        recorder_segments: 0,
        recorder_records: 0,
        recorder_incomplete_segments: 0,
        recorder_lag_us: 0,
        recorder_latency: LatencyDistribution::default(),
        recorder_reason: "runtime unavailable".to_owned(),
        recorder_capture_run_id: String::new(),
        recorder_active_segment_id: 0,
        recorder_manifest_complete: false,
        visible_bid_rows: 0,
        visible_ask_rows: 0,
        futures_public_receive_latency: LatencyDistribution::default(),
        futures_market_receive_latency: LatencyDistribution::default(),
        status,
        observation_appendix: None,
    }
}
fn empty_queue() -> QueueSnapshot {
    QueueSnapshot {
        capacity: 0,
        depth: 0,
        high_water_mark: 0,
        drops: 0,
        coalesced: 0,
        oldest_age_us: 0,
    }
}

fn empty_latency() -> LatencySummary {
    LatencySummary {
        count: 0,
        p50_us: 0,
        p95_us: 0,
        p99_us: 0,
        max_us: 0,
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Focus {
    Navigation,
    Main,
    Actions,
}
struct App {
    client: UnixOperatorClient,
    #[cfg(feature = "roadmap-6-analysis")]
    book: book_controls::BookControls,
    receipt: ReadReceipt,
    decision: decision_controls::DecisionControls,
    source_controls: source_controls::SourceControls,
    snapshot: OperatorSnapshot,
    policy: Result<v2_runtime_core::GlobalAccountPolicyView, String>,
    top_account_policy: Result<v2_runtime_core::TopAccountPolicyView, String>,
    top_position_policy: Result<v2_runtime_core::TopPositionPolicyView, String>,
    focus: Focus,
    selected_panel: usize,
    status: String,
    quit: bool,
}
impl App {
    fn new() -> Self {
        let mut client = UnixOperatorClient::new();
        let result = client.snapshot();
        let mut app = Self::from_initial_reply(client, result);
        app.decision = decision_controls::DecisionControls::default();
        // Started on a run, the console opens on what it decides.
        if app.decision.has_run() {
            app.selected_panel = DECISION_PANEL;
        }
        app
    }

    fn refresh(&mut self) {
        let result = self.client.snapshot();
        self.receive_snapshot(result, false);
        self.refresh_settings_controls();
        #[cfg(feature = "roadmap-6-analysis")]
        self.refresh_book();
        if self.selected_panel == DECISION_PANEL {
            self.decision.refresh();
        }
    }
    fn command(&mut self, command: OperatorCommand) {
        let result = self.client.execute(command);
        self.receive_snapshot(result, true);
        self.refresh_settings_controls();
        #[cfg(feature = "roadmap-6-analysis")]
        self.refresh_book();
    }
    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                #[cfg(feature = "roadmap-6-analysis")]
                if self.handle_learning_key(key) || self.handle_book_key(key) {
                    return;
                }
                if self.handle_sources_key(key) {
                    return;
                }
                match classify_key(self.selected_panel, key) {
                    Some(ControlResolution::Dispatch(command)) => self.command(command),
                    Some(ControlResolution::Denied(action)) => self.panel_action_denied(action),
                    None => self.handle_key(key.code),
                }
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                self.focus = if mouse.column < 30 {
                    Focus::Navigation
                } else {
                    Focus::Main
                };
                if mouse.column < 30 {
                    self.selected_panel =
                        usize::from(mouse.row.saturating_sub(2)).min(DECISION_PANEL);
                }
            }
            Event::Resize(_, _) => self.status = "Terminal resized — layout recomputed".to_owned(),
            _ => {}
        }
    }
    fn handle_key(&mut self, key: KeyCode) {
        #[cfg(feature = "roadmap-6-analysis")]
        if key == KeyCode::Char('6') {
            self.selected_panel = 5;
            return;
        }
        if key == KeyCode::Char(char::from(b'1' + DECISION_PANEL as u8)) {
            self.selected_panel = DECISION_PANEL;
            return;
        }
        match key {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Navigation => Focus::Main,
                    Focus::Main => Focus::Actions,
                    Focus::Actions => Focus::Navigation,
                }
            }
            KeyCode::Char('1') => {
                self.focus = Focus::Navigation;
                self.selected_panel = 0;
            }
            KeyCode::Char('2') => {
                self.focus = Focus::Navigation;
                self.selected_panel = 1;
            }
            KeyCode::Char('3') => {
                self.focus = Focus::Navigation;
                self.selected_panel = 2;
            }
            KeyCode::Char('4') => {
                self.focus = Focus::Navigation;
                self.selected_panel = 3;
            }
            KeyCode::Char('5') => {
                self.focus = Focus::Navigation;
                self.selected_panel = 4;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.selected_panel = (self.selected_panel + 1).min(DECISION_PANEL)
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected_panel = self.selected_panel.saturating_sub(1)
            }
            KeyCode::Char('?') => self.status = self.action_hint().to_owned(),
            _ => {}
        }
    }

    fn panel_action_denied(&mut self, action: &str) {
        self.status = format!(
            "'{action}' is not available in {} panel",
            panel_name(self.selected_panel)
        );
    }

    fn action_hint(&self) -> &'static str {
        #[cfg(feature = "roadmap-6-analysis")]
        if self.selected_panel == 5 {
            return "Analysis: [ / ] summary / evidence / learning / book · descriptive only · Settings F10/F11 · q quit";
        }
        #[cfg(feature = "roadmap-6-analysis")]
        if self.selected_panel == 2 && self.book.visible {
            return "Book settings: F10 normal · e enable · w bands · c cadence · r concentration · z coverage · n depletion · R recovery · a Apply · Ctrl+P feed";
        }
        #[cfg(feature = "roadmap-6-analysis")]
        if self.selected_panel == 2 && self.book.learning_visible {
            return "Learning: F11 normal · e enable · c cadence · r retention · n pairs · a Apply while CLOSED · Ctrl+P feed";
        }
        self.source_action_hint()
            .unwrap_or_else(|| action_hint(self.selected_panel))
    }
}

fn draw(frame: &mut Frame, app: &App) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(8),
            Constraint::Length(4),
        ])
        .split(frame.area());
    let cached = app.receipt.banner();
    let live = cached.is_none() && snapshot_is_live(&app.snapshot);
    let runtime_status = if cached.is_some() {
        "OPERATOR READ UNAVAILABLE"
    } else if runtime_is_attached(&app.snapshot) {
        "RUNTIME ATTACHED"
    } else {
        "RUNTIME UNAVAILABLE"
    };
    let mode = cached.unwrap_or(if live { "LIVE PUBLIC" } else { "OFFLINE" });
    let header = vec![
        Line::from(vec![
            Span::styled(
                " V2 MARKET INTELLIGENCE WORKSTATION ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            if cached.is_some() {
                Span::styled(
                    format!("● {mode}"),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                status_span("● ", mode)
            },
            Span::raw("  "),
            if cached.is_some() {
                Span::styled(
                    format!("● {runtime_status}"),
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )
            } else {
                status_span("● ", runtime_status)
            },
        ]),
        Line::from(vec![
            Span::raw(format!(
                " {:<8} · Binance Futures public streams · ",
                app.snapshot.applied_pair
            )),
            status_span(
                if cached.is_some() {
                    "CACHED BOOK "
                } else {
                    "BOOK "
                },
                &app.snapshot.market_state,
            ),
            Span::raw(if cached.is_some() {
                " · CACHED SESSION "
            } else {
                " · SESSION "
            }),
            status_span(
                "",
                if app.snapshot.session == SessionState::Open {
                    "OPEN / LOCKED"
                } else {
                    "CLOSED"
                },
            ),
            Span::raw(" · SHADOW ONLY · LIVE ORDERS DISABLED"),
        ]),
    ];
    frame.render_widget(
        Paragraph::new(header).block(Block::default().borders(Borders::ALL)),
        outer[0],
    );
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(24), Constraint::Percentage(76)])
        .split(outer[1]);
    draw_navigation(frame, body[0], app);
    draw_main(frame, body[1], app);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                format!(" {}", app.receipt.failure().unwrap_or(&app.status)),
                Style::default().fg(Color::Yellow),
            )),
            Line::from(app.action_hint()),
        ])
        .block(
            Block::default()
                .title(" Events / actions ")
                .borders(Borders::ALL),
        ),
        outer[2],
    );
}
fn draw_navigation(frame: &mut Frame, area: Rect, app: &App) {
    let list = List::new(
        [
            "Overview",
            "Market data",
            "Settings",
            "Runtime health",
            "Audit / replay",
            #[cfg(feature = "roadmap-6-analysis")]
            "Analysis",
            "Decision",
        ]
        .into_iter()
        .map(ListItem::new),
    )
    .block(
        Block::default()
            .title(if app.focus == Focus::Navigation {
                " Panels *"
            } else {
                " Panels "
            })
            .borders(Borders::ALL),
    )
    .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));
    let mut state = ListState::default();
    state.select(Some(app.selected_panel));
    frame.render_stateful_widget(list, area, &mut state);
}
fn draw_main(frame: &mut Frame, area: Rect, app: &App) {
    if app.selected_panel == DECISION_PANEL {
        crate::decision_view::draw_decision(frame, area, app.decision.board());
        return;
    }
    match app.selected_panel {
        0 => draw_overview_workspace(frame, area, &app.snapshot),
        1 => draw_market_workspace(frame, area, &app.snapshot),
        2 => app.draw_settings_page(frame, area),
        3 => draw_runtime_health_workspace(frame, area, &app.snapshot),
        #[cfg(feature = "roadmap-6-analysis")]
        5 => app.draw_book(frame, area, false),
        _ => draw_audit_workspace(frame, area, &app.snapshot),
    }
}

#[cfg(feature = "roadmap-5e")]
fn draw_audit_workspace(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    draw_observation_view(frame, area, snapshot);
}

#[cfg(not(feature = "roadmap-5e"))]
fn draw_audit_workspace(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("Audit / replay"),
            Line::from("  snapshot identity is supplied by runtime"),
            Line::from(format!(
                "  revision={:?} fingerprint={:?}",
                snapshot.revision, snapshot.fingerprint
            )),
            Line::from("  console is not an execution authority"),
        ])
        .wrap(ratatui::widgets::Wrap { trim: true })
        .block(
            Block::default()
                .title(" Audit / replay ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

pub fn run() -> io::Result<()> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;
    let mut app = App::new();
    while !app.quit {
        app.refresh();
        terminal.draw(|frame| draw(frame, &app))?;
        if event::poll(Duration::from_millis(250))? {
            app.handle_event(event::read()?);
        }
    }
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;
    Ok(())
}

#[cfg(test)]
#[path = "tui_spec.rs"]
mod spec;
