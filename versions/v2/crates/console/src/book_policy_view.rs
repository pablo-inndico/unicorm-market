//! Snapshot-only book panels; bars and layout are presentation only.
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Row, Table},
    Frame,
};
use v2_analysis_contracts::operator_book::*;
pub(crate) fn draw(frame: &mut Frame, area: Rect, v: &BookView) {
    let p = v.applied.as_ref();
    let rows = vec![
        Row::new(vec![
            String::from("e Enabled"),
            on(v.staged.enabled).into(),
            p.map_or("--", |p| on(p.enabled)).into(),
        ]),
        Row::new(vec![
            "w Band edges bps".into(),
            bands(&v.staged.band_edges_bps),
            p.map_or("--".into(), |p| bands(&p.band_edges_bps)),
        ]),
        Row::new(vec![
            "c Cadence us".into(),
            v.staged.sample_cadence_us.to_string(),
            p.map_or("--".into(), |p| p.sample_cadence_us.to_string()),
        ]),
        Row::new(vec![
            "r Concentration".into(),
            v.staged.concentration_min_share.to_string(),
            p.map_or("--".into(), |p| p.concentration_min_share.to_string()),
        ]),
        Row::new(vec![
            "z Coverage bps".into(),
            v.staged.persistence_min_coverage_bps.to_string(),
            p.map_or("--".into(), |p| p.persistence_min_coverage_bps.to_string()),
        ]),
        Row::new(vec![
            "n Depletion".into(),
            v.staged.depletion_trigger_fraction.to_string(),
            p.map_or("--".into(), |p| p.depletion_trigger_fraction.to_string()),
        ]),
        Row::new(vec![
            "R Recovery".into(),
            v.staged.recovery_fraction.to_string(),
            p.map_or("--".into(), |p| p.recovery_fraction.to_string()),
        ]),
    ];
    let areas = Layout::vertical([Constraint::Length(6), Constraint::Min(8)]).split(area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(if v.session_open {
                "OPEN / LOCKED"
            } else {
                "CLOSED / editable"
            }),
            Line::from(format!(
                "Applied revision {} · hash {}",
                label(v.applied_revision),
                label(v.applied_fingerprint)
            )),
            Line::from("F10 normal Settings · e/w/c/r/z/n/R stage · a Apply · Ctrl+P feed"),
            Line::from("Shared complete Settings · display L5/L20 does not limit analysis"),
        ])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Book analysis settings "),
        ),
        areas[0],
    );
    frame.render_widget(
        Table::new(
            rows,
            [
                Constraint::Length(23),
                Constraint::Fill(1),
                Constraint::Fill(1),
            ],
        )
        .header(
            Row::new(["PROPERTY", "SELECTED", "RUNTIME"]).style(Style::default().fg(Color::Cyan)),
        )
        .block(Block::default().borders(Borders::ALL)),
        areas[1],
    );
}
fn on(v: bool) -> &'static str {
    if v {
        "ON"
    } else {
        "OFF"
    }
}

fn label(v: Option<u64>) -> String {
    v.map_or_else(|| "--".into(), |v| v.to_string())
}
fn bands(v: &[v2_runtime_core::BasisPoints]) -> String {
    v.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}
