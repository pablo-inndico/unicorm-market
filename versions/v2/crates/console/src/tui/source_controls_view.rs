//! Aligned external policy presentation; ON is configuration, never live proof.
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
};
use v2_runtime_core::{ObservationControlsView, OperatorSnapshot, SessionState};

pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    base: &OperatorSnapshot,
    reply: &Result<ObservationControlsView, String>,
) {
    let v = match reply {
        Ok(v)
            if v.applied_revision == base.applied_revision
                && v.applied_fingerprint == base.applied_fingerprint
                && v.session == base.session =>
        {
            v
        }
        Ok(_) => {
            message(frame, area, "Sources refreshing: runtime identity changed");
            return;
        }
        Err(error) => {
            message(frame, area, &format!("Sources unavailable: {error}"));
            return;
        }
    };
    if area.width < 35 || area.height < 15 {
        message(
            frame,
            area,
            "Sources: needs35columns/15rows; resize or s for Settings",
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(10),
        Constraint::Min(2),
    ])
    .split(area);
    let session = if v.session == SessionState::Closed {
        "CLOSED · editable"
    } else {
        "OPEN / LOCKED"
    };
    let supported = if v.runtime_supported {
        "CONFIGURATION ONLY"
    } else {
        "UNSUPPORTED BUILD"
    };
    let identity = match (v.applied_revision, v.applied_fingerprint) {
        (Some(r), Some(h)) => format!("Applied rev {r} · hash {h}"),
        _ => "UNCONFIGURED · Apply required".into(),
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(format!("{session} · {supported}")),
            Line::from(identity),
            Line::from(format!(
                "Public feed control {} · assessed {}us",
                on(v.capture_enabled),
                v.assessed_at_us
            )),
        ]),
        rows[0],
    );
    let labels = [
        "Executed trades",
        "RPI depth L1000",
        "Reference prices",
        "Current OI",
        "Partial liqs",
        "OI datasets",
        "Observation view",
    ];
    let table_rows = labels.into_iter().enumerate().map(|(i, label)| {
        Row::new(vec![
            Cell::from(format!("F{}", i + 2)),
            Cell::from(label),
            Cell::from(on(v.staged_enabled[i])).style(color(Some(v.staged_enabled[i]))),
            Cell::from(v.applied_enabled.map_or("-", |bits| on(bits[i])))
                .style(color(v.applied_enabled.map(|bits| bits[i]))),
        ])
    });
    frame.render_widget(
        Table::new(
            table_rows,
            [
                Constraint::Length(3),
                Constraint::Min(12),
                Constraint::Length(8),
                Constraint::Length(7),
            ],
        )
        .column_spacing(1)
        .header(
            Row::new(["KEY", "SOURCE", "SELECTED", "RUNTIME"])
                .style(Style::default().fg(Color::Cyan)),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Sources · s settings "),
        ),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("Liquidations are partial. Historical OI is dataset-only."),
            Line::from("F2-F8 stage one flag; a applies the full Settings snapshot."),
            Line::from("ON means configured. See Market / Audit for actual availability."),
            Line::from("Recording is separate; these controls never enable retention."),
        ]),
        rows[2],
    );
}
fn message(frame: &mut Frame, area: Rect, text: &str) {
    let text: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(Color::Yellow))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Sources · s settings "),
            ),
        area,
    );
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
#[cfg(test)]
#[path = "source_controls_view_spec.rs"]
mod spec;
