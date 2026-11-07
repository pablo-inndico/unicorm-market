use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::{OperatorSnapshot, SessionState};

use crate::market_view_format::duration;
use crate::settings_columns::ComparisonColumns;
use crate::settings_compact::draw_compact;

const AUTHORITY_COLUMNS: ComparisonColumns = ComparisonColumns::new(15, 24);
const IDENTITY_COLUMNS: ComparisonColumns = ComparisonColumns::new(15, 42);

pub(crate) fn draw_settings_workspace(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    if area.width < 96 || area.height < 32 {
        draw_compact(frame, area, snapshot);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(8),
            Constraint::Min(13),
            Constraint::Length(10),
        ])
        .split(area);
    frame.render_widget(identity_card(snapshot), rows[0]);

    let middle = columns(rows[1]);
    frame.render_widget(market_card(snapshot), middle[0]);
    frame.render_widget(operation_card(snapshot), middle[1]);

    let bottom = columns(rows[2]);
    frame.render_widget(cost_card(snapshot), bottom[0]);
    frame.render_widget(controls_card(snapshot), bottom[1]);
}

fn identity_card(snapshot: &OperatorSnapshot) -> Paragraph<'static> {
    card(
        " Lifecycle & identity ",
        vec![
            Line::from(vec![
                Span::raw("  State       "),
                state_span(&snapshot.settings_state),
                Span::raw("    Sync       "),
                state_span(&snapshot.settings_sync_state),
            ]),
            value_line(
                "Service state",
                if snapshot.session == SessionState::Closed {
                    "CLOSED · settings editable"
                } else {
                    "OPEN · settings locked"
                },
            ),
            IDENTITY_COLUMNS.header("SAVED", "RUNTIME"),
            IDENTITY_COLUMNS.row(
                "Identity",
                &format!(
                    "revision {} · fingerprint {}",
                    optional(snapshot.revision, "staged"),
                    optional(snapshot.fingerprint, "staged")
                ),
                &format!(
                    "revision {} · fingerprint {}",
                    optional(snapshot.applied_revision, "none"),
                    optional(snapshot.applied_fingerprint, "none")
                ),
            ),
        ],
    )
}

fn market_card(snapshot: &OperatorSnapshot) -> Paragraph<'static> {
    card(
        " Market input ",
        vec![
            AUTHORITY_COLUMNS.header("SELECTED", "RUNTIME"),
            AUTHORITY_COLUMNS.row("Pair", &snapshot.pair, &snapshot.applied_pair),
            AUTHORITY_COLUMNS.row(
                "Visible rows",
                &snapshot.book_depth,
                &snapshot.applied_book_depth,
            ),
            AUTHORITY_COLUMNS.row(
                "Streams",
                &snapshot.subscriptions,
                &snapshot.applied_subscriptions,
            ),
            value_line("Feed state", feed_control_status(snapshot)),
            value_line("Source", &snapshot.market_source),
            AUTHORITY_COLUMNS.row(
                "Funding policy",
                enabled(snapshot.funding_policy_sampler_enabled),
                enabled(snapshot.applied_funding_policy_sampler_enabled),
            ),
            AUTHORITY_COLUMNS.row(
                "Funding timing",
                &format!(
                    "poll {} / stale {}",
                    duration(snapshot.funding_policy_poll_us),
                    duration(snapshot.funding_policy_stale_after_us)
                ),
                &format!(
                    "poll {} / stale {}",
                    duration(snapshot.applied_funding_policy_poll_us),
                    duration(snapshot.applied_funding_policy_stale_after_us)
                ),
            ),
            AUTHORITY_COLUMNS.row(
                "Provider basis",
                enabled(snapshot.provider_basis_sampler_enabled),
                enabled(snapshot.applied_provider_basis_sampler_enabled),
            ),
            AUTHORITY_COLUMNS.row(
                "Basis timing",
                &format!(
                    "poll {} / stale {}",
                    duration(snapshot.provider_basis_poll_us),
                    duration(snapshot.provider_basis_stale_after_us)
                ),
                &format!(
                    "poll {} / stale {}",
                    duration(snapshot.applied_provider_basis_poll_us),
                    duration(snapshot.applied_provider_basis_stale_after_us)
                ),
            ),
        ],
    )
}

fn operation_card(snapshot: &OperatorSnapshot) -> Paragraph<'static> {
    card(
        " Operation & context ",
        vec![
            AUTHORITY_COLUMNS.header("SELECTED", "RUNTIME"),
            AUTHORITY_COLUMNS.row(
                "Leverage",
                &format!("{:.1}x", snapshot.leverage),
                &format!("{:.1}x", snapshot.applied_leverage),
            ),
            value_line("Capital", format!("{:.2} USDT", snapshot.capital_quote)),
            value_line("Operation", duration(snapshot.operation_horizon_us)),
            value_line(
                "Derived windows",
                format!(
                    "fast {} · slow {}",
                    duration(snapshot.fast_context_window_us),
                    duration(snapshot.slow_context_window_us)
                ),
            ),
            value_line("Readiness", &snapshot.context_readiness),
            value_line("Recording", &snapshot.recorder_reason),
            value_line(
                "Coverage",
                format!(
                    "fast {} / slow {} bps",
                    snapshot.fast_coverage_bps, snapshot.slow_coverage_bps
                ),
            ),
        ],
    )
}

fn cost_card(snapshot: &OperatorSnapshot) -> Paragraph<'static> {
    card(
        " Costs & policy ",
        vec![
            value_line(
                "Fees",
                format!(
                    "entry {:.2} · exit {:.2} bps",
                    snapshot.entry_fee_bps, snapshot.exit_fee_bps
                ),
            ),
            value_line(
                "Explicit cost",
                format!("{:.2} bps", snapshot.explicit_cost_bps),
            ),
            value_line(
                "Uncertainty",
                format!("{:.2} bps", snapshot.uncertainty_bps),
            ),
            value_line(
                "Conservative",
                format!("{:.2} bps", snapshot.conservative_cost_bps),
            ),
            value_line(
                "Authority",
                format!(
                    "barriers {} · payoff {}",
                    snapshot.barrier_status, snapshot.payoff_status
                ),
            ),
            state_line("Deferred", "Risk/Execution limits"),
        ],
    )
}

fn controls_card(snapshot: &OperatorSnapshot) -> Paragraph<'static> {
    card(
        " Operator controls ",
        vec![
            value_line("History", "m memory-only · a saves when CLOSED"),
            value_line("Settings", "p pair · +/- leverage · d depth · t stream"),
            value_line("Samplers", "f funding · b basis · Shift keys tune timing"),
            value_line("Apply", "a persists the complete candidate"),
            value_line("Market feed", "Ctrl+P enables/disables while CLOSED"),
            value_line("Session", "o open · x close from Overview"),
            value_line("Context policy", &snapshot.context_policy_version),
            value_line("Next action", next_action(snapshot)),
        ],
    )
}

fn columns(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area)
}

fn card(title: &'static str, lines: Vec<Line<'static>>) -> Paragraph<'static> {
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(Block::default().title(title).borders(Borders::ALL))
}

pub(crate) fn value_line(label: &str, value: impl Into<String>) -> Line<'static> {
    Line::from(format!("  {label:<15}{}", value.into()))
}

pub(crate) fn state_line(label: &str, state: &str) -> Line<'static> {
    Line::from(vec![Span::raw(format!("  {label:<15}")), state_span(state)])
}

fn state_span(state: &str) -> Span<'static> {
    Span::styled(
        state.to_owned(),
        Style::default()
            .fg(state_color(state))
            .add_modifier(Modifier::BOLD),
    )
}

pub(crate) fn optional(value: Option<u64>, fallback: &str) -> String {
    value.map_or_else(|| fallback.to_owned(), |value| value.to_string())
}

pub(crate) const fn enabled(value: bool) -> &'static str {
    if value { "ENABLED" } else { "DISABLED" }
}
pub(crate) fn next_action(snapshot: &OperatorSnapshot) -> &'static str {
    if snapshot.session == SessionState::Open {
        "press x in Overview to close the session before editing"
    } else if snapshot.settings_sync_state.contains("IN SYNC") {
        "settings are in sync; Ctrl+P controls the public feed"
    } else {
        "review selected/runtime differences; press a to apply"
    }
}
fn feed_control_status(snapshot: &OperatorSnapshot) -> &'static str {
    if snapshot.settings_state == "UNAVAILABLE" {
        "UNAVAILABLE · runtime not attached"
    } else if snapshot.market_source == "disabled by operator" {
        "OFFLINE · Ctrl+P enables while CLOSED"
    } else if snapshot.market_source == "not started" {
        "NOT STARTED · Ctrl+P enables while CLOSED"
    } else {
        "ONLINE · Ctrl+P disables while CLOSED"
    }
}

fn state_color(state: &str) -> Color {
    if state == "SAVED" || state.contains("IN SYNC") {
        Color::Green
    } else if state.contains("PENDING") || state.contains("LOCKED") || state.contains("WARMING") {
        Color::Yellow
    } else if state.contains("UNAVAILABLE") || state.contains("INVALID") {
        Color::Red
    } else {
        Color::Gray
    }
}
