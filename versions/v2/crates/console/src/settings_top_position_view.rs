//! F3 policy projection only: no source calls, configuration mutation or metrics.
use crate::{market_view_format::duration, settings_columns::ComparisonColumns};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
};
use v2_runtime_core::{
    GlobalAccountPolicyView, OperatorSnapshot, SessionState, TopPositionPolicyView,
    TopPositionRuntimePolicy as Policy,
};
pub(crate) fn draw_settings_top_position_workspace(
    frame: &mut Frame,
    area: Rect,
    base: &OperatorSnapshot,
    f1: &Result<GlobalAccountPolicyView, String>,
    f2: &Result<v2_runtime_core::TopAccountPolicyView, String>,
    f3: &Result<TopPositionPolicyView, String>,
) {
    let rows = Layout::vertical([Constraint::Length(8), Constraint::Min(0)]).split(area);
    crate::settings_top_account_view::draw_settings_top_account_workspace(
        frame, rows[1], base, f1, f2,
    );
    let view = match f3 {
        Ok(v)
            if v.applied_revision == base.applied_revision
                && v.applied_fingerprint == base.applied_fingerprint
                && v.session == base.session =>
        {
            v
        }
        Ok(_) => {
            message(frame, rows[0], "F3 refreshing: runtime identity changed");
            return;
        }
        Err(e) => {
            message(frame, rows[0], &format!("F3 unavailable: {e}"));
            return;
        }
    };
    let columns = ComparisonColumns::new(15, 18);
    let status = if !view.runtime_supported {
        "UNSUPPORTED BUILD"
    } else {
        match view.runtime_policy {
            Policy::Unapplied => "UNCONFIGURED",
            Policy::Disabled => "OFF",
            Policy::RequiresApply => "APPLY REQUIRED",
            Policy::Current => "CONFIGURED (not live status)",
        }
    };
    let session = if view.session == SessionState::Closed {
        "CLOSED"
    } else {
        "OPEN / LOCKED"
    };
    let lines = vec![
        columns.header("SELECTED", "RUNTIME"),
        columns.styled_row(
            "Sampler",
            on(view.staged_enabled),
            view.applied_enabled.map_or("unavailable", on),
            color(Some(view.staged_enabled)),
            color(view.applied_enabled),
        ),
        columns.row(
            "Poll",
            &duration(view.staged_poll_us),
            &view
                .applied_poll_us
                .map_or_else(|| "unavailable".into(), duration),
        ),
        columns.row(
            "Max data age",
            &duration(view.staged_max_age_us),
            &view
                .applied_max_age_us
                .map_or_else(|| "unavailable".into(), duration),
        ),
        Line::from(format!(
            "  {session} · {status} · capture {}",
            on(view.capture_enabled)
        )),
        Line::from(format!(
            "  rev {} · hash {} · v/V/Y stage; a apply",
            number(view.applied_revision),
            number(view.applied_fingerprint)
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Top trader positions · F3 policy "),
        ),
        rows[0],
    );
}
fn message(frame: &mut Frame, area: Rect, message: &str) {
    frame.render_widget(
        Paragraph::new(message.to_owned())
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Top trader positions · F3 policy "),
            )
            .style(Style::default().fg(Color::Yellow)),
        area,
    );
}
fn number(v: Option<u64>) -> String {
    v.map_or_else(|| "unavailable".into(), |v| v.to_string())
}
fn on(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}
fn color(v: Option<bool>) -> Style {
    Style::default().fg(match v {
        Some(true) => Color::Green,
        Some(false) => Color::Red,
        None => Color::DarkGray,
    })
}
