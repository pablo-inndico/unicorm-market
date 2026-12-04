//! Render the existing lifecycle projection; no training or market calculation.
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Borders, Paragraph, Row, Table, Wrap},
};
use v2_analysis_contracts::operator_adaptive::*;
pub fn draw(f: &mut Frame, area: Rect, v: Option<&AdaptiveView>, settings: bool) {
    let panel = |title| Block::default().borders(Borders::ALL).title(title);
    if area.width < 50 || area.height < 18 {
        f.render_widget(
            Paragraph::new(
                "SHADOW learning\nResize to 50 columns /18 rows.\nSettings F11 · Ctrl+P feed",
            )
            .wrap(Wrap { trim: true })
            .block(panel(" Learning ")),
            area,
        );
        return;
    }
    let Some(v) = v else {
        f.render_widget(
            Paragraph::new("SHADOW lifecycle not supplied. Refresh pending; runtime continues.")
                .wrap(Wrap { trim: true })
                .block(panel(" Learning ")),
            area,
        );
        return;
    };
    let areas = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(if settings { 7 } else { 0 }),
        Constraint::Min(6),
    ])
    .split(area);
    f.render_widget(Paragraph::new(format!("SHADOW · {}\nSettings rev {} · hash {}\nF11 normal Settings · e/c/r/n stage · a Apply · Ctrl+P feed",if v.session_open{"OPEN / LOCKED"}else{"CLOSED / editable"},v.source_revision.map_or("--".into(),|n|n.to_string()),v.source_fingerprint.map_or("--".into(),|n|format!("{n:016x}"))))
        .wrap(Wrap{trim:true}).style(Style::default().fg(Color::Yellow)).block(panel(" Adaptive models · no predictive admission ")),areas[0]);
    if settings {
        let values = |p: PolicyView| {
            [
                if p.enabled { "ON".into() } else { "OFF".into() },
                p.update_interval_us.to_string(),
                p.retention_us.to_string(),
                p.minimum_pairs.to_string(),
            ]
        };
        let staged = values(v.staged);
        let applied = v.applied.map(values);
        let names = [
            "e Enabled",
            "c Update us",
            "r Retention us",
            "n Future pairs",
        ];
        let rows = (0..4).map(|k| {
            Row::new(vec![
                names[k].into(),
                staged[k].clone(),
                applied.as_ref().map_or("--".into(), |a| a[k].clone()),
            ])
        });
        f.render_widget(
            Table::new(
                rows,
                [
                    Constraint::Length(17),
                    Constraint::Fill(1),
                    Constraint::Fill(1),
                ],
            )
            .header(
                Row::new(["PROPERTY", "SELECTED", "RUNTIME"])
                    .style(Style::default().fg(Color::Cyan)),
            )
            .block(panel(" Complete shared Settings · canonical units ")),
            areas[1],
        );
    }
    let text = if let Some(l) = &v.lifecycle {
        format!(
            "{} · {}\nActive {}\nCandidate {}\nRows {} · mature {} · pending {} · excluded {}\nFuture pairs {} · coalesced {} · switches {}\nLast fit us {} · next due us {}\nLearning bytes {} · epoch {}\nA due tick never forces a switch. Risk approval remains separate.",
            l.state,
            l.reason,
            l.active_id.as_deref().unwrap_or("--"),
            l.candidate_id.as_deref().unwrap_or("--"),
            l.recorded,
            l.mature,
            l.pending,
            l.excluded,
            l.paired,
            l.coalesced,
            l.promotions,
            l.last_training_us.map_or("--".into(), |n| n.to_string()),
            l.next_due_us.map_or("--".into(), |n| n.to_string()),
            l.requested_bytes,
            l.epoch
        )
    } else {
        "WAITING · lifecycle not published yet\nNo numerical forecast or trading permission.\nEnable book analysis with F10 before enabling learning.".into()
    };
    f.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: true })
            .block(panel(" Learning lifecycle · runtime snapshot ")),
        areas[2],
    );
}
