//! The Shadows panel: every shadow position of the run as a table row.
//!
//! Read from the `kind=position` rows of the chain log, as recorded by the
//! supervisor (`entry-flow::supervisor`): entry and exit, the move before
//! costs, the notional, the net in bps and in quote currency, and why it
//! closed. The open one shows its entry only. Nothing is computed here but
//! the sum of the recorded net results.
use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};
use v2_execution_store::FlowRow;

use crate::decision_board::DecisionBoard;
use crate::decision_view::clock;

/// One shadow position as recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShadowRow {
    pub side: String,
    pub opened_at_us: u64,
    pub closed_at_us: Option<u64>,
    pub entry_mid: Option<f64>,
    pub exit_mid: Option<f64>,
    pub move_bps: Option<f64>,
    pub notional_quote: Option<f64>,
    pub net_bps: Option<f64>,
    pub net_quote: Option<f64>,
    pub reason: String,
    pub best_bps: Option<f64>,
    pub worst_bps: Option<f64>,
}

fn field(detail: &str, key: &str) -> Option<f64> {
    word(detail, key).and_then(|value| value.parse().ok())
}

fn word<'a>(detail: &'a str, key: &str) -> Option<&'a str> {
    detail
        .split(';')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

/// The positions of `rows`, oldest first; an open one last.
#[must_use]
pub fn shadows(rows: &[FlowRow]) -> Vec<ShadowRow> {
    let mut out = Vec::new();
    let mut open: Option<ShadowRow> = None;
    for row in rows.iter().filter(|row| row.kind == "position") {
        let detail = row.detail.as_str();
        match row.verdict.as_str() {
            "Opened" => {
                open = Some(ShadowRow {
                    side: row.side.clone(),
                    opened_at_us: row.at_us,
                    entry_mid: field(detail, "mid"),
                    notional_quote: field(detail, "notional_quote"),
                    reason: "open".to_owned(),
                    ..ShadowRow::default()
                });
            }
            "Closed" => {
                open = None;
                out.push(ShadowRow {
                    side: row.side.clone(),
                    opened_at_us: field(detail, "opened_at_us").map_or(0, |at| at as u64),
                    closed_at_us: Some(row.at_us),
                    entry_mid: field(detail, "entry_mid"),
                    exit_mid: field(detail, "mid"),
                    move_bps: field(detail, "result_bps"),
                    notional_quote: field(detail, "notional_quote"),
                    net_bps: field(detail, "net_bps"),
                    net_quote: field(detail, "net_quote"),
                    reason: word(detail, "reason").unwrap_or("—").to_owned(),
                    best_bps: field(detail, "best_bps"),
                    worst_bps: field(detail, "worst_bps"),
                });
            }
            _ => {}
        }
    }
    out.extend(open);
    out
}

fn num(value: Option<f64>, decimals: usize) -> String {
    value.map_or_else(|| "—".to_owned(), |v| format!("{v:+.decimals$}"))
}

fn plain(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}"))
}

fn reason_words(reason: &str) -> &str {
    match reason {
        "absorbed" => "wall ahead absorbed (take profit)",
        "behind_gave" => "wall behind gave (cut)",
        "stop" => "volatility stop",
        "deadline" => "one hour passed",
        "open" => "still open",
        other => other,
    }
}

/// Draws the Shadows panel of `board`.
pub(crate) fn draw_shadows(frame: &mut Frame, area: Rect, board: Result<&DecisionBoard, &str>) {
    let block = Block::default()
        .title(" Shadows · positions managed by the supervisor · times UTC · + gain, − loss ")
        .borders(Borders::ALL);
    let board = match board {
        Ok(board) => board,
        Err(why) => {
            frame.render_widget(Paragraph::new(why.to_owned()).block(block), area);
            return;
        }
    };
    let header = Row::new([
        "#",
        "Side",
        "Opened",
        "Closed",
        "Held",
        "Entry",
        "Exit",
        "Move bps",
        "Size $",
        "Net bps",
        "Net $",
        "Best",
        "Worst",
        "Why it closed",
    ])
    .style(Style::default().add_modifier(Modifier::BOLD));
    let mut total_bps = 0.0;
    let mut total_quote = 0.0;
    let rows: Vec<Row> = board
        .shadows
        .iter()
        .enumerate()
        .map(|(index, shadow)| {
            total_bps += shadow.net_bps.unwrap_or(0.0);
            total_quote += shadow.net_quote.unwrap_or(0.0);
            let color = match shadow.net_bps {
                Some(net) if net > 0.0 => Color::Green,
                Some(_) => Color::Red,
                None => Color::Yellow,
            };
            let held = shadow.closed_at_us.map_or_else(
                || "—".to_owned(),
                |closed| {
                    let s = closed.saturating_sub(shadow.opened_at_us) / 1_000_000;
                    format!("{}m{:02}s", s / 60, s % 60)
                },
            );
            Row::new([
                Cell::from(format!("{}", index + 1)),
                Cell::from(shadow.side.clone()),
                Cell::from(clock(shadow.opened_at_us)),
                Cell::from(shadow.closed_at_us.map_or_else(|| "—".to_owned(), clock)),
                Cell::from(held),
                Cell::from(plain(shadow.entry_mid)),
                Cell::from(plain(shadow.exit_mid)),
                Cell::from(num(shadow.move_bps, 1)),
                Cell::from(plain(shadow.notional_quote)),
                Cell::from(num(shadow.net_bps, 1)),
                Cell::from(num(shadow.net_quote, 2)),
                Cell::from(num(shadow.best_bps, 1)),
                Cell::from(num(shadow.worst_bps, 1)),
                Cell::from(reason_words(&shadow.reason).to_owned()),
            ])
            .style(Style::default().fg(color))
        })
        .collect();
    let closed = board.shadows.iter().filter(|s| s.net_bps.is_some()).count();
    let won = board
        .shadows
        .iter()
        .filter(|s| s.net_bps.is_some_and(|n| n > 0.0))
        .count();
    let widths = [
        Constraint::Length(3),
        Constraint::Length(6),
        Constraint::Length(9),
        Constraint::Length(9),
        Constraint::Length(7),
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Length(9),
        Constraint::Length(7),
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Min(20),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .block(block.title_bottom(format!(
            " Closed {closed} · won {won} · net {total_bps:+.1} bps · {total_quote:+.2} $ "
        )));
    frame.render_widget(table, area);
}

#[cfg(test)]
#[path = "shadows_view_spec.rs"]
mod spec;
