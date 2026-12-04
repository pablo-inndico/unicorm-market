//! Snapshot-only summary/evidence pages; no sign, range or health calculation.
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap},
};
use v2_analysis_contracts::{analysis_channel::*, operator_explanation::*};
#[path = "analysis_view/format.rs"]
mod format;
use format::*;

pub fn draw(
    frame: &mut Frame,
    area: Rect,
    view: Option<&AnalysisAssessmentView>,
    error: Option<&str>,
    evidence: bool,
) {
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(format!(
                "UNAVAILABLE\n{error}\nRefresh pending; ordinary views remain available."
            ))
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(Color::Yellow))
            .block(panel(" Analysis ")),
            area,
        );
        return;
    }
    let Some(v) = view else {
        frame.render_widget(Paragraph::new("Assessment section not supplied by this service.\nExisting book pages remain available with [ / ].\nSettings / F10 configures analysis.").wrap(Wrap{trim:true}).block(panel(" Analysis ")),area);
        return;
    };
    if area.width < 40 || area.height < 15 {
        frame.render_widget(Paragraph::new("Analysis unavailable in this viewport. Resize for at least40 columns /15 rows of content.").wrap(Wrap{trim:true}).block(panel(" Analysis · resize ")),area);
        return;
    }
    let short = area.height < 25;
    let regions = Layout::vertical([
        Constraint::Length(if short { 4 } else { 6 }),
        Constraint::Min(3),
        Constraint::Length(if short { 3 } else { 5 }),
    ])
    .split(area);
    let identity = v.explanation.as_ref().map_or_else(
        || "No current analytical publication".into(),
        |e| {
            format!(
                "{} · H {} · rev {} · hash {:016x}",
                e.pair,
                crate::market_view_format::duration(e.horizon_us),
                e.source_revision,
                e.source_fingerprint
            )
        },
    );
    let header = if short {
        vec![
            Line::from(v.explanation.as_ref().map_or_else(
                || v.status.clone(),
                |e| {
                    format!(
                        "{} · {} · H {}",
                        v.status,
                        e.pair,
                        crate::market_view_format::duration(e.horizon_us)
                    )
                },
            )),
            Line::from(v.explanation.as_ref().map_or_else(
                || v.reason.clone(),
                |e| {
                    format!(
                        "rev {} · hash {:016x}",
                        e.source_revision, e.source_fingerprint
                    )
                },
            )),
        ]
    } else {
        vec![
            Line::from(format!("Snapshot {} · {}", v.status, v.reason)),
            Line::from(identity),
            Line::from(format!(
                "Canonical gen {} · seq {}",
                v.source_generation, v.sequence
            )),
            Line::from(v.message.clone()),
        ]
    };
    frame.render_widget(
        Paragraph::new(header)
            .style(Style::default().fg(state_color(&v.status)))
            .wrap(Wrap { trim: true })
            .block(panel(" Analysis · descriptive evidence ")),
        regions[0],
    );
    if let Some(e) = &v.explanation {
        if evidence {
            draw_evidence(frame, regions[1], e);
        } else {
            draw_summary(frame, regions[1], e);
        }
    } else {
        frame.render_widget(Paragraph::new(format!("{}\n{}\nSettings / F10: enable analysis, then Apply while CLOSED.\nCtrl+P controls public data from Settings.",v.status,v.message)).wrap(Wrap{trim:true}).block(panel(" Thesis / Terminal range ")),regions[1]);
    }
    frame.render_widget(
        Paragraph::new(if short {
            vec![Line::from(format!(
                "p95 {} · range {}",
                v.metrics
                    .as_ref()
                    .map_or_else(|| "--".into(), |m| number_us(m.p95_us)),
                v.explanation
                    .as_ref()
                    .map_or("--", |e| e.opportunity_reason.as_str())
            ))]
        } else {
            telemetry(v)
        })
        .wrap(Wrap { trim: true })
        .block(panel(if short {
            " Latency · [ / ] pages "
        } else {
            " Analysis delivery / latency "
        })),
        regions[2],
    );
}
fn draw_summary(frame: &mut Frame, area: Rect, e: &ExplanationView) {
    let regions = if area.width >= 100 {
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).split(area)
    } else {
        Layout::vertical([Constraint::Length(6), Constraint::Min(4)]).split(area)
    };
    let thesis = vec![
        Line::from(format!("{} · {}", e.thesis_state, e.thesis_code)),
        Line::from(e.agreement.clone().unwrap_or_else(|| "UNAVAILABLE".into())),
        Line::from(e.thesis_text.clone()),
        Line::from("Support/conflict describes book and executed flow."),
    ];
    frame.render_widget(
        Paragraph::new(thesis)
            .style(
                Style::default().fg(if e.agreement.as_deref() == Some("CONFLICT") {
                    Color::Yellow
                } else {
                    state_color(&e.thesis_state)
                }),
            )
            .wrap(Wrap { trim: true })
            .block(panel(" Thesis ")),
        regions[0],
    );
    let mut range = vec![
        Line::from(format!(
            "{} · {}",
            e.opportunity_state, e.opportunity_reason
        )),
        Line::from(e.opportunity_text.clone()),
    ];
    if let Some(bits) = e.terminal_return_bits {
        let x = bits.map(f64::from_bits);
        range.push(Line::from(format!("center {:>10.4} bps", x[0])));
        for (k, label) in ["q10", "q50", "q90"].into_iter().enumerate() {
            range.push(Line::from(format!("{label:<6} {:>10.4} bps", x[k + 1])));
        }
        range.push(Line::from("Terminal quantiles, not a hit probability."));
        if let Some(m) = &e.model {
            range.push(Line::from(format!(
                "{} / {} / {}",
                m.kind, m.version, m.feature_version
            )));
        }
    } else {
        range.push(Line::from(
            "No numerical range or probability is available.",
        ));
    }
    range.push(Line::from("Execution / Risk approval is separate."));
    frame.render_widget(
        Paragraph::new(range)
            .style(Style::default().fg(state_color(&e.opportunity_state)))
            .wrap(Wrap { trim: true })
            .block(panel(" Terminal range ")),
        regions[1],
    );
}
fn draw_evidence(frame: &mut Frame, area: Rect, e: &ExplanationView) {
    if area.height < 14 {
        let rows = e.rows.iter().map(|r| {
            Row::new([
                Cell::from(metric(r.metric)),
                Cell::from(if r.reason == "NONE" {
                    format!("{} {}", number(r.value()), r.unit.label())
                } else {
                    r.reason.clone()
                }),
            ])
            .style(Style::default().fg(relation_color(&r.relation)))
        });
        frame.render_widget(
            Table::new(rows, [Constraint::Length(18), Constraint::Min(19)])
                .block(panel(" Evidence / reasons ")),
            area,
        );
        return;
    }
    if area.width < 100 {
        let rows = e.rows.iter().map(|r| {
            Row::new(vec![format!(
                "{}  {} {}\n{} · {}",
                metric(r.metric),
                number(r.value()),
                r.unit.label(),
                r.relation,
                r.reason
            )])
            .height(2)
            .style(Style::default().fg(relation_color(&r.relation)))
        });
        frame.render_widget(
            Table::new(rows, [Constraint::Min(1)]).block(panel(" Evidence / reasons ")),
            area,
        );
        return;
    }
    let rows = e.rows.iter().map(|r| {
        Row::new(vec![
            Cell::from(metric(r.metric)),
            Cell::from(ratatui::text::Text::from(number(r.value())).alignment(Alignment::Right)),
            Cell::from(r.unit.label()),
            Cell::from(r.relation.clone()),
            Cell::from(r.reason.clone()),
            Cell::from(r.source.as_ref().map_or_else(
                || "--".into(),
                |s| format!("{} g{} #{}", s.owner, s.generation, s.sequence),
            )),
        ])
        .style(Style::default().fg(relation_color(&r.relation)))
    });
    frame.render_widget(
        Table::new(
            rows,
            [
                Constraint::Length(20),
                Constraint::Length(12),
                Constraint::Length(9),
                Constraint::Length(16),
                Constraint::Min(22),
                Constraint::Length(27),
            ],
        )
        .header(
            Row::new(["EVIDENCE", "VALUE", "UNIT", "ROLE", "REASON", "SOURCE"])
                .style(Style::default().fg(Color::Cyan)),
        )
        .block(panel(
            " Evidence / reasons · native units; -- means unavailable ",
        )),
        area,
    );
}
