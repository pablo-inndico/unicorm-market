//! Additive policy card; configured source data remains runtime-owned.
use crate::{market_view_format::duration, settings_columns::ComparisonColumns};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
};
use v2_runtime_core::{
    GlobalAccountPolicyView, GlobalAccountRuntimePolicy as Policy, OperatorSnapshot, SessionState,
};
pub(crate) fn draw_settings_policy_workspace(
    frame: &mut Frame,
    area: Rect,
    base: &OperatorSnapshot,
    policy: &Result<GlobalAccountPolicyView, String>,
) {
    let view = match policy {
        Ok(v)
            if v.applied_revision == base.applied_revision
                && v.applied_fingerprint == base.applied_fingerprint
                && v.session == base.session =>
        {
            v
        }
        Ok(_) => return banner(frame, area, base, "F1 refreshing: runtime identity changed"),
        Err(reason) => return banner(frame, area, base, &format!("F1 unavailable: {reason}")),
    };
    if area.height < 22 || area.width < 54 {
        return banner(
            frame,
            area,
            base,
            "F1 policy: enlarge terminal for selected/runtime controls",
        );
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(8), Constraint::Min(1)])
        .split(area);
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
            optional_on(view.applied_enabled),
            color(Some(view.staged_enabled)),
            color(view.applied_enabled),
        ),
        columns.row(
            "Poll",
            &duration(view.staged_poll_us),
            &optional_duration(view.applied_poll_us),
        ),
        columns.row(
            "Max data age",
            &duration(view.staged_max_age_us),
            &optional_duration(view.applied_max_age_us),
        ),
        Line::from(format!(
            "  {session} · {status} · capture {}",
            on(view.capture_enabled)
        )),
        Line::from(format!(
            "  rev {} · hash {} · g/J/K stage; a apply",
            number(view.applied_revision),
            number(view.applied_fingerprint)
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Global accounts · policy "),
        ),
        rows[0],
    );
    crate::settings_view::draw_settings_workspace(frame, rows[1], base);
}
fn banner(frame: &mut Frame, area: Rect, base: &OperatorSnapshot, message: &str) {
    crate::settings_view::draw_settings_workspace(frame, area, base);
    if area.height > 0 {
        let strip = Rect::new(
            area.x.saturating_add(1),
            area.y.saturating_add(area.height - 1),
            area.width.saturating_sub(2),
            1,
        );
        frame.render_widget(
            Paragraph::new(message.to_owned()).style(Style::default().fg(Color::DarkGray)),
            strip,
        );
    }
}
fn number(v: Option<u64>) -> String {
    v.map_or_else(|| "unavailable".into(), |v| v.to_string())
}
fn optional_duration(v: Option<u64>) -> String {
    v.map_or_else(|| "unavailable".into(), duration)
}
fn on(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}
fn optional_on(v: Option<bool>) -> &'static str {
    v.map_or("unavailable", on)
}
fn color(v: Option<bool>) -> Style {
    Style::default().fg(match v {
        Some(true) => Color::Green,
        Some(false) => Color::Red,
        None => Color::DarkGray,
    })
}
