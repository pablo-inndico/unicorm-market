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
    /// The run folder it was recorded in.
    pub run: String,
    pub side: String,
    pub opened_at_us: u64,
    pub closed_at_us: Option<u64>,
    pub entry_mid: Option<f64>,
    pub exit_mid: Option<f64>,
    pub move_bps: Option<f64>,
    pub notional_quote: Option<f64>,
    pub net_bps: Option<f64>,
    pub net_quote: Option<f64>,
    pub gross_quote: Option<f64>,
    pub cost_quote: Option<f64>,
    pub reason: String,
    pub best_bps: Option<f64>,
    pub worst_bps: Option<f64>,
    /// Why it opened and what closed it, in words.
    pub why_opened: String,
    pub why_closed: String,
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
                    why_opened: crate::shadows_why::opened(detail),
                    why_closed: "still open".to_owned(),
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
                    gross_quote: field(detail, "gross_quote"),
                    cost_quote: field(detail, "cost_quote"),
                    reason: word(detail, "reason").unwrap_or("—").to_owned(),
                    best_bps: field(detail, "best_bps"),
                    worst_bps: field(detail, "worst_bps"),
                    why_opened: crate::shadows_why::opened(detail),
                    why_closed: crate::shadows_why::closed(detail),
                    ..ShadowRow::default()
                });
            }
            _ => {}
        }
    }
    out.extend(open);
    out
}

/// The positions of the earlier runs and of `current`'s `rows`, oldest
/// first, each with the run it was recorded in.
#[must_use]
pub fn journal(current: &std::path::Path, rows: &[FlowRow]) -> Vec<ShadowRow> {
    let name = |folder: &std::path::Path| {
        folder
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned()
    };
    let mut all: Vec<ShadowRow> = crate::shadows_history::earlier(current)
        .into_iter()
        .flat_map(|(run, rows): (String, Vec<FlowRow>)| {
            shadows(&rows).into_iter().map(move |mut shadow| {
                shadow.run.clone_from(&run);
                if shadow.closed_at_us.is_none() {
                    // An earlier run stopped with it open: it never closed.
                    "stopped".clone_into(&mut shadow.reason);
                    "the run was stopped while it was open".clone_into(&mut shadow.why_closed);
                }
                shadow
            })
        })
        .collect();
    let live = name(current);
    all.extend(shadows(rows).into_iter().map(|mut shadow| {
        shadow.run.clone_from(&live);
        shadow
    }));
    all.sort_by_key(|shadow| shadow.opened_at_us);
    all
}

fn num(value: Option<f64>, decimals: usize) -> String {
    value.map_or_else(|| "—".to_owned(), |v| format!("{v:+.decimals$}"))
}

/// A result cell: positive is a gain for either side, green; negative a
/// loss, red.
fn signed(value: Option<f64>, decimals: usize) -> Cell<'static> {
    let color = match value {
        Some(v) if v > 0.0 => Color::Green,
        Some(v) if v < 0.0 => Color::Red,
        _ => Color::Gray,
    };
    Cell::from(num(value, decimals)).style(Style::default().fg(color))
}

fn plain(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}"))
}

/// Draws the Shadows panel of `board`.
pub(crate) fn draw_shadows(frame: &mut Frame, area: Rect, board: Result<&DecisionBoard, &str>) {
    let block = Block::default()
        .title(" Shadows · positions managed by the supervisor · times UTC · results: + gain (green), − loss (red), for long and short alike ")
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
        "Run",
        "Side",
        "Opened",
        "Closed",
        "Held",
        "Entry",
        "Exit",
        "Gross bps",
        "Size $",
        "Net bps",
        "Gross $",
        "Fees $",
        "Net $",
        "Best",
        "Worst",
        "Why it closed",
    ])
    .style(Style::default().add_modifier(Modifier::BOLD));
    let mut total_bps = 0.0;
    let mut total_quote = 0.0;
    let mut total_fees = 0.0;
    let rows: Vec<Row> = board
        .shadows
        .iter()
        .enumerate()
        .map(|(index, shadow)| {
            total_bps += shadow.net_bps.unwrap_or(0.0);
            total_quote += shadow.net_quote.unwrap_or(0.0);
            total_fees += shadow.cost_quote.unwrap_or(0.0);
            let side_color = if shadow.side == "long" {
                Color::Green
            } else {
                Color::Red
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
                Cell::from(crate::shadows_history::run_label(&shadow.run)),
                Cell::from(shadow.side.clone()).style(Style::default().fg(side_color)),
                Cell::from(clock(shadow.opened_at_us)),
                Cell::from(shadow.closed_at_us.map_or_else(|| "—".to_owned(), clock)),
                Cell::from(held),
                Cell::from(plain(shadow.entry_mid)),
                Cell::from(plain(shadow.exit_mid)),
                signed(shadow.move_bps, 1),
                Cell::from(plain(shadow.notional_quote)),
                signed(shadow.net_bps, 1),
                signed(shadow.gross_quote, 2),
                Cell::from(
                    shadow
                        .cost_quote
                        .map_or_else(|| "—".to_owned(), |c| format!("-{c:.2}")),
                )
                .style(Style::default().fg(Color::Red)),
                signed(shadow.net_quote, 2),
                signed(shadow.best_bps, 1),
                signed(shadow.worst_bps, 1),
                Cell::from(crate::shadows_why::reason_words(&shadow.reason).to_owned()),
            ])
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
        Constraint::Length(10),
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
        Constraint::Length(7),
        Constraint::Length(8),
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Min(20),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .block(block.title_bottom(format!(
            " Closed {closed} · won {won} · fees -{total_fees:.2} $ · net {total_bps:+.1} bps = {total_quote:+.2} $ "
        )));
    let why_height = (board.shadows.len() as u16 * 2 + 2)
        .min(area.height / 2)
        .max(4);
    let [top, bottom] =
        ratatui::layout::Layout::vertical([Constraint::Min(4), Constraint::Length(why_height)])
            .areas(area);
    frame.render_widget(table, top);
    let lines: Vec<ratatui::text::Line> = board
        .shadows
        .iter()
        .enumerate()
        .rev()
        .flat_map(|(index, shadow)| {
            [
                ratatui::text::Line::from(format!("#{} opened: {}", index + 1, shadow.why_opened)),
                ratatui::text::Line::from(format!("   closed: {}", shadow.why_closed))
                    .style(Style::default().fg(Color::Gray)),
            ]
        })
        .collect();
    let why = Paragraph::new(lines)
        .wrap(ratatui::widgets::Wrap { trim: false })
        .block(
            Block::default()
                .title(" Why · newest first · as recorded at the open and at the close ")
                .borders(Borders::ALL),
        );
    frame.render_widget(why, bottom);
}

#[cfg(test)]
#[path = "shadows_view_spec.rs"]
mod spec;
