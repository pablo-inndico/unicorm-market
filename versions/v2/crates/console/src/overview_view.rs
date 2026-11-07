use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::{OperatorSnapshot, SessionState};

use crate::market_view_format::duration;

pub(crate) fn draw_overview_workspace(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    if area.width < 88 || area.height < 25 {
        draw_compact(frame, area, snapshot);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(10),
            Constraint::Min(9),
            Constraint::Length(6),
        ])
        .split(area);
    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(rows[0]);

    frame.render_widget(
        card(
            " Session authority ",
            vec![
                state_line("Session", session_state(snapshot)),
                state_line("Settings", &snapshot.settings_state),
                state_line("Sync", &snapshot.settings_sync_state),
                value_line("Mode", "SHADOW ONLY · live orders disabled"),
                value_line("Runtime ticks", snapshot.ticks.to_string()),
                identity_line(snapshot),
            ],
        ),
        top[0],
    );
    frame.render_widget(
        card(
            " Market readiness ",
            vec![
                state_line("Book", &snapshot.market_state),
                value_line("Source", &snapshot.market_source),
                value_line("Pair", &snapshot.applied_pair),
                value_line(
                    "Freshness",
                    format!(
                        "{} us · seq {}",
                        snapshot.market_last_event_age_us, snapshot.market_last_sequence
                    ),
                ),
                value_line(
                    "Flow",
                    format!(
                        "{} events · {} gaps",
                        snapshot.market_events, snapshot.market_gaps
                    ),
                ),
                value_line(
                    "Canonical / view",
                    format!(
                        "L{} retained {}/{} · {} · gen {}",
                        snapshot.canonical_depth_limit,
                        snapshot.retained_bid_levels,
                        snapshot.retained_ask_levels,
                        snapshot.applied_book_depth,
                        snapshot.market_source_generation
                    ),
                ),
                value_line("Reason", &snapshot.market_reason),
            ],
        ),
        top[1],
    );
    frame.render_widget(
        card(
            " Pipeline readiness ",
            vec![
                value_line(
                    "Canonical",
                    format!(
                        "revision {} · ingress {} us · canonical {} us",
                        snapshot.canonical_revision,
                        snapshot.ingress_lag_us,
                        snapshot.canonical_lag_us
                    ),
                ),
                state_line("Context", &snapshot.context_readiness),
                value_line(
                    "Windows",
                    format!(
                        "operation {} · fast {} · slow {}",
                        duration(snapshot.operation_horizon_us),
                        duration(snapshot.fast_context_window_us),
                        duration(snapshot.slow_context_window_us)
                    ),
                ),
                value_line(
                    "Evidence",
                    format!(
                        "candidates {} · net-value {} · life {}",
                        snapshot.candidate_observations,
                        snapshot.net_value_observations,
                        duration(snapshot.signal_life_us)
                    ),
                ),
                value_line(
                    "Payoff authority",
                    format!(
                        "barriers {} · payoff {}",
                        snapshot.barrier_status, snapshot.payoff_status
                    ),
                ),
                state_line("Risk / Entry / Execution", "DEFERRED"),
            ],
        ),
        rows[1],
    );
    frame.render_widget(
        card(
            " Operator guidance ",
            vec![
                value_line("Next action", next_action(snapshot)),
                value_line(
                    "Detach safety",
                    "Closing this TUI does not stop the runtime or close the session",
                ),
            ],
        ),
        rows[2],
    );
}

fn draw_compact(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let lines = vec![
        state_line("Session", session_state(snapshot)),
        state_line("Settings", &snapshot.settings_sync_state),
        state_line("Market", &snapshot.market_state),
        value_line("Source", &snapshot.market_source),
        value_line("Pair", &snapshot.applied_pair),
        value_line(
            "Runtime",
            format!(
                "rev {} · ticks {}",
                snapshot.canonical_revision, snapshot.ticks
            ),
        ),
        state_line("Context", &snapshot.context_readiness),
        state_line("Decision stages", "DEFERRED"),
        Line::from(""),
        value_line("Next action", next_action(snapshot)),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(" Overview · compact ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn card<'a>(title: &'a str, lines: Vec<Line<'a>>) -> Paragraph<'a> {
    Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(Block::default().title(title).borders(Borders::ALL))
}

fn state_line<'a>(label: &str, state: &'a str) -> Line<'a> {
    Line::from(vec![
        Span::raw(format!("  {label:<21}")),
        Span::styled(
            state.to_owned(),
            Style::default()
                .fg(state_color(state))
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

fn value_line<'a>(label: &str, value: impl Into<String>) -> Line<'a> {
    Line::from(format!("  {label:<21}{}", value.into()))
}

fn identity_line(snapshot: &OperatorSnapshot) -> Line<'static> {
    value_line(
        "Applied identity",
        format!(
            "rev {} · fp {}",
            optional(snapshot.applied_revision, "none"),
            optional(snapshot.applied_fingerprint, "none")
        ),
    )
}

fn optional(value: Option<u64>, fallback: &str) -> String {
    value.map_or_else(|| fallback.to_owned(), |value| value.to_string())
}

fn session_state(snapshot: &OperatorSnapshot) -> &'static str {
    if snapshot.session == SessionState::Open {
        "OPEN / LOCKED"
    } else {
        "CLOSED"
    }
}

fn next_action(snapshot: &OperatorSnapshot) -> &'static str {
    if snapshot.settings_state == "UNAVAILABLE" {
        "Start or reconnect the V2 runtime service"
    } else if !snapshot.settings_sync_state.contains("IN SYNC") {
        "Close the session if needed, review Settings, then apply"
    } else if snapshot.market_source == "disabled by operator" {
        "Open Settings and press Ctrl+P to enable public market data"
    } else if snapshot.market_state != "VALID" {
        "Wait for a fresh sequence-valid market snapshot"
    } else if snapshot.session == SessionState::Closed {
        "Press o to open the analysis session"
    } else {
        "Observe market and runtime health; decision stages are deferred"
    }
}

fn state_color(state: &str) -> Color {
    if matches!(
        state,
        "VALID" | "HEALTHY" | "OPEN / LOCKED" | "IN SYNC" | "SAVED"
    ) || state.contains("PINNED / IN SYNC")
    {
        Color::Green
    } else if matches!(state, "CLOSED" | "STALE" | "RECOVERING" | "DEGRADED")
        || state.contains("PENDING")
        || state.contains("WARMING")
    {
        Color::Yellow
    } else if state.contains("INVALID")
        || state.contains("GAP_DETECTED")
        || state.contains("UNAVAILABLE")
        || state.contains("SATURATED")
    {
        Color::Red
    } else {
        Color::Gray
    }
}
