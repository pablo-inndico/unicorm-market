//! Snapshot-only book panels; bars and layout are presentation only.
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Row, Table, Wrap},
};
use v2_analysis_contracts::operator_book::*;
pub(crate) fn draw(
    frame: &mut Frame,
    area: Rect,
    reply: &Result<BookView, String>,
    settings: bool,
    page: usize,
) {
    let v = match reply {
        Ok(v) => v,
        Err(e) => {
            frame.render_widget(
                Paragraph::new(format!("Analysis unavailable: {e}")).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Book analysis "),
                ),
                area,
            );
            return;
        }
    };
    draw_snapshot(frame, area, v, settings, page);
}
/// Borrow the original received section; do not clone it on each render.
pub(crate) fn draw_snapshot(
    frame: &mut Frame,
    area: Rect,
    v: &BookView,
    settings: bool,
    page: usize,
) {
    if settings {
        return crate::book_policy_view::draw(frame, area, v);
    }
    let regions = Layout::vertical([
        Constraint::Length(7),
        Constraint::Min(5),
        Constraint::Length(4),
    ])
    .split(area);
    let color = if v.status == "ADVISORY" {
        Color::Green
    } else if v.status == "DISABLED" {
        Color::Red
    } else {
        Color::Yellow
    };
    let header = vec![
        Line::from(format!("{} · {} · {}", v.status, v.pair, v.reason)),
        Line::from(format!(
            "rev {} · hash {} · {}",
            label(v.applied_revision),
            label(v.applied_fingerprint),
            v.route
        )),
        Line::from(format!(
            "generation {} · seq {} · source age {}us",
            v.source_generation,
            v.sequence,
            label(v.age_us)
        )),
        Line::from(format!(
            "p50/p95/p99 {}/{}/{}us · {} · {} samples",
            label(v.metrics.p50_us),
            label(v.metrics.p95_us),
            label(v.metrics.p99_us),
            v.metrics.readiness,
            v.metrics.samples
        )),
        Line::from(format!(
            "owned {}B · coalesced {} · deadlines {} · publish skips {}",
            v.metrics.owned_bytes,
            v.metrics.replacements,
            v.metrics.deadline_misses,
            v.metrics.publication_skips
        )),
    ];
    frame.render_widget(
        Paragraph::new(header)
            .style(Style::default().fg(color))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Book analysis · descriptive / NOT a forecast "),
            ),
        regions[0],
    );
    let band = |b: &BookBandRow| format!("{}-{}", b.lower_bps, b.upper_bps);
    let (title, labels, rows): (&str, Vec<&str>, Vec<Row>) = match page % 5 {
        0 | 1 => {
            let cumulative = page == 1;
            (
                if cumulative {
                    " Cumulative depth "
                } else {
                    " Depth / imbalance "
                },
                vec![
                    "BAND bps",
                    "BID quote",
                    "ASK quote",
                    "IMBALANCE",
                    "STATE B/A",
                ],
                v.bands
                    .iter()
                    .map(|b| {
                        Row::new(vec![
                            band(b),
                            num(if cumulative {
                                b.bid_cumulative_quote
                            } else {
                                b.bid_quote
                            }),
                            num(if cumulative {
                                b.ask_cumulative_quote
                            } else {
                                b.ask_quote
                            }),
                            meter(b.imbalance),
                            format!("{} / {}", b.bid_reason, b.ask_reason),
                        ])
                    })
                    .collect(),
            )
        }
        2 => (
            " Concentrations / interior spacing ",
            vec!["BAND", "BID price/share", "ASK price/share", "GAP bps B/A"],
            v.bands
                .iter()
                .map(|b| {
                    Row::new(vec![
                        band(b),
                        format!("{} / {}", num(b.bid_top_price), num(b.bid_top_share)),
                        format!("{} / {}", num(b.ask_top_price), num(b.ask_top_share)),
                        format!("{} / {}", num(b.bid_gap_bps), num(b.ask_gap_bps)),
                    ])
                })
                .collect(),
        ),
        3 => (
            " Observed additions / reductions (quote) / recovery ",
            vec![
                "BAND",
                "BID + / -",
                "ASK + / -",
                "BID recovery",
                "ASK recovery",
            ],
            v.bands
                .iter()
                .map(|b| {
                    Row::new(vec![
                        band(b),
                        format!(
                            "{} / {}",
                            num(b.bid_addition_quote),
                            num(b.bid_reduction_quote)
                        ),
                        format!(
                            "{} / {}",
                            num(b.ask_addition_quote),
                            num(b.ask_reduction_quote)
                        ),
                        format!("{} {}", num(b.bid_recovery), b.bid_recovery_state),
                        format!("{} {}", num(b.ask_recovery), b.ask_recovery_state),
                    ])
                })
                .collect(),
        ),
        _ => (
            " Sampled persistence ",
            vec!["SIDE / PRICE", "OCCUPANCY", "COVER bps", "RUN us", "STATE"],
            v.anchors
                .iter()
                .map(|a| {
                    Row::new(vec![
                        format!("{} {}", a.side, num(Some(a.price))),
                        num(a.occupancy),
                        a.coverage_bps.to_string(),
                        a.run_us.to_string(),
                        if a.ready {
                            "READY".into()
                        } else {
                            a.reason.clone()
                        },
                    ])
                })
                .collect(),
        ),
    };
    let widths = (0..labels.len())
        .map(|_| Constraint::Fill(1))
        .collect::<Vec<_>>();
    frame.render_widget(
        Table::new(rows, widths)
            .header(Row::new(labels).style(Style::default().fg(Color::Cyan)))
            .block(Block::default().borders(Borders::ALL).title(title)),
        regions[1],
    );
    let reason = v
        .bands
        .iter()
        .find(|b| b.bid_reason != "READY" || b.ask_reason != "READY")
        .map_or_else(
            || v.reason.clone(),
            |b| {
                format!(
                    "{}-{}bps: BID {} / ASK {}",
                    b.lower_bps, b.upper_bps, b.bid_reason, b.ask_reason
                )
            },
        );
    let reason = match page % 5 {
        2 => v.bands.first().map_or(reason.clone(), |b| {
            format!(
                "BID {}; ASK {}",
                b.bid_structure_reason, b.ask_structure_reason
            )
        }),
        4 => v.anchors.iter().find(|a| !a.ready).map_or_else(
            || {
                format!(
                    "{} anchors · sampled occupancy, NOT order lifetime",
                    v.anchors.len()
                )
            },
            |a| {
                format!(
                    "{} {:.2}: {} · sampled occupancy",
                    a.side, a.price, a.reason
                )
            },
        ),
        _ => reason,
    };
    frame.render_widget(Paragraph::new(vec![Line::from(format!("[ / ] pages · {}/5: depth / cumulative / structure / recovery / persistence",page%5+1)),Line::from(format!("-- = missing · {reason}")),Line::from(v.provenance.as_ref().map_or_else(||"No analytical publication".into(),|p|if page%5==3{format!("Fixed recovery anchor: {:.2} · seq {} · sampled changes, NOT cancellations",p.recovery_anchor_midpoint,p.recovery_anchor_sequence)}else{format!("Midpoint {:.2} · calculated {}us · fast window {}us",p.midpoint,p.calculated_at_us,p.fast_window_us)}))]).wrap(Wrap{trim:true}),regions[2]);
}
fn num(v: Option<f64>) -> String {
    v.map_or_else(|| "--".into(), |v| format!("{v:.2}"))
}
fn meter(v: Option<f64>) -> String {
    v.map_or_else(
        || "--".into(),
        |v| format!("{v:+.2} {}", "▰".repeat((v.abs() * 5.).round() as usize)),
    )
}
#[cfg(test)]
#[path = "book_view_spec.rs"]
mod spec;

fn label(v: Option<u64>) -> String {
    v.map_or_else(|| "--".into(), |v| v.to_string())
}
