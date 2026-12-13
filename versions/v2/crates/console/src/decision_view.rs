//! The decision panel: one screen with what the running flow recorded.
//! Snapshot-only: every number is read by `decision_board`, none computed.
//! Every number carries its unit: USD for money, USDT for prices, bps for
//! distances (1 bp = 0.01 % of price), % for shares and vote strength.
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
};

use crate::decision_board::{DecisionBoard, Tally, TradeRow, Zone};

fn bold(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::default().add_modifier(Modifier::BOLD))
}

fn label(text: &str) -> Span<'static> {
    Span::styled(format!("{text:<12}"), Style::default().fg(Color::Cyan))
}

fn note(text: &str) -> Line<'static> {
    Line::from(vec![
        label(""),
        Span::styled(text.to_owned(), Style::default().fg(Color::DarkGray)),
    ])
}

/// A recorded role net as an arrow, a word and its value in % of a full
/// vote: a net of 1 is every piece of the role voting at full strength.
fn net_span(net: Option<f64>) -> Span<'static> {
    match net {
        Some(net) if net > 0.0 => Span::styled(
            format!("▲ up   {:>3.0} %", 100.0 * net),
            Style::default().fg(Color::Green),
        ),
        Some(net) if net < 0.0 => Span::styled(
            format!("▼ down {:>3.0} %", -100.0 * net),
            Style::default().fg(Color::Red),
        ),
        Some(_) => Span::raw("· flat   0 %"),
        None => Span::styled("· no reading", Style::default().fg(Color::DarkGray)),
    }
}

fn tally(tally: &Tally) -> String {
    if tally.is_empty() {
        return "none yet".into();
    }
    let parts: Vec<String> = tally
        .iter()
        .map(|(word, count)| format!("{count} {word}"))
        .collect();
    parts.join(" · ")
}

fn total(tally: &Tally) -> u64 {
    tally.iter().map(|(_, count)| count).sum()
}

fn zone(name: &str, zone: Option<&Zone>) -> String {
    zone.map_or_else(
        || format!("{name}: none"),
        |zone| {
            format!(
                "{name} {:.1} bps away, held {} broke {}",
                zone.distance_bps, zone.held, zone.broken
            )
        },
    )
}

fn clock(us: u64) -> String {
    let seconds = us / 1_000_000 % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn now_span(board: &DecisionBoard) -> Span<'static> {
    let warming: Vec<&str> = board
        .warm_up
        .iter()
        .filter(|(_, state)| state != "ready")
        .map(|(role, _)| role.as_str())
        .collect();
    if board.last_call == "long" || board.last_call == "short" {
        let side = board.last_call.to_uppercase();
        Span::styled(
            format!("SIGNAL {side}"),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else if !warming.is_empty() {
        let roles = warming.join(", ");
        Span::styled(
            format!("WARMING UP {roles}"),
            Style::default().fg(Color::Yellow),
        )
    } else {
        let why = &board.last_no_trade;
        Span::styled(
            format!("NO ENTRY · {why}"),
            Style::default().fg(Color::Yellow),
        )
    }
}

fn summary(board: &DecisionBoard) -> Vec<Line<'static>> {
    let healthy = board
        .routes
        .iter()
        .all(|(_, health, drops)| health == "running" && *drops == 0);
    let price = board.last_mid.map_or_else(
        || "—".into(),
        |(mid, at)| format!("{mid:.1} USDT ({} UTC)", clock(at)),
    );
    let mut lines = vec![
        Line::from(vec![
            label("Run"),
            Span::raw(format!(
                "up {} min · {} · {} dropped · price {price}",
                board.uptime_us / 60_000_000,
                if healthy {
                    "feeds healthy"
                } else {
                    "FEED PROBLEM"
                },
                board.dropped
            )),
        ]),
        Line::from(vec![label("Now"), now_span(board)]),
        note("vote per role, in % of a full vote (every piece at full strength)"),
    ];
    for pair in board.roles.chunks(2) {
        let mut spans = vec![label("")];
        for role in pair {
            spans.push(Span::raw(format!("{:<14}", role.name)));
            spans.push(net_span(role.net));
            spans.push(Span::raw("          "));
        }
        lines.push(Line::from(spans));
    }
    if let Some(long) = board.long_share {
        lines.push(Line::from(vec![
            label("Side share"),
            Span::raw(format!(
                "long {:.0} % · short {:.0} % of the slow vote · move {}",
                100.0 * long,
                100.0 * (1.0 - long),
                board.move_state
            )),
        ]));
    }
    lines.push(Line::from(vec![
        label("Zones"),
        Span::raw(format!(
            "{} · {}",
            zone("ceiling", board.ceiling.as_ref()),
            zone("floor", board.floor.as_ref())
        )),
    ]));
    lines.push(Line::from(vec![
        label("Candidates"),
        bold(format!("fusion {}", total(&board.fusion))),
        Span::raw(format!(" ({})", tally(&board.fusion))),
    ]));
    lines.push(Line::from(vec![
        label(""),
        Span::raw(format!("fusion by channel role: {}", tally(&board.channel))),
    ]));
    lines.push(Line::from(vec![
        label(""),
        Span::raw(format!(
            "clock control {} ({})",
            total(&board.clock),
            tally(&board.clock)
        )),
    ]));
    lines.push(Line::from(vec![
        label("Paths"),
        Span::raw(format!(
            "ended by · fusion: {} · clock: {}",
            tally(&board.fusion_paths),
            tally(&board.clock_paths)
        )),
    ]));
    lines.push(Line::from(vec![
        label("Trades"),
        bold(format!(
            "{} open · {} closed · {:+.2} USD net after all costs",
            u8::from(board.open_position),
            board.trades.len(),
            board.closed_net_quote
        )),
    ]));
    lines.push(note(
        "counts are records · 1 bp = 0.01 % of price · $ = USD",
    ));
    if let Some(error) = &board.chain_error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    lines
}

fn trade_row(trade: &TradeRow) -> Row<'static> {
    let bps = |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format!("{v:.1}"));
    let net = if trade.net_quote >= 0.0 {
        Color::Green
    } else {
        Color::Red
    };
    Row::new(vec![
        Cell::from(clock(trade.opened_at_us)),
        Cell::from(trade.side.clone()),
        Cell::from(trade.entry_leg.clone()),
        Cell::from(format!("{:.2}", trade.quantity * trade.entry_price)),
        Cell::from(format!("{:.1}", trade.entry_price)),
        Cell::from(bps(trade.target_bps)),
        Cell::from(bps(trade.stop_bps)),
        Cell::from(format!("{:.1}", trade.exit_price)),
        Cell::from(trade.exit.clone()),
        Cell::from(format!("{:.2}", trade.cost_quote)),
        Cell::from(format!("{:+.2}", trade.net_quote)).style(Style::default().fg(net)),
    ])
}

/// Draws `board`, or why there is none.
pub(crate) fn draw_decision(frame: &mut Frame, area: Rect, board: Result<&DecisionBoard, &str>) {
    let board = match board {
        Ok(board) => board,
        Err(why) => {
            let text = format!(
                "No run to show: {why}\nStart the console inside a run folder, or set V2_FLOW_RUN to one."
            );
            let block = Block::default().title(" Decision ").borders(Borders::ALL);
            frame.render_widget(Paragraph::new(text).block(block), area);
            return;
        }
    };
    let summary = summary(board);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(summary.len() as u16 + 2),
            Constraint::Min(4),
        ])
        .split(area);
    let name = board.folder.file_name().and_then(|n| n.to_str());
    let title = format!(" Decision · {} ", name.unwrap_or("run"));
    let block = Block::default().title(title).borders(Borders::ALL);
    frame.render_widget(Paragraph::new(summary).block(block), rows[0]);
    let header = Row::new([
        "UTC", "Side", "Leg", "Size $", "In USDT", "TP bps", "SL bps", "Out USDT", "Closed",
        "Cost $", "Net $",
    ])
    .style(Style::default().fg(Color::Cyan));
    let newest: Vec<Row> = board.trades.iter().rev().map(trade_row).collect();
    let widths = [8, 5, 5, 7, 9, 6, 6, 9, 8, 7, 7].map(Constraint::Length);
    let block = Block::default()
        .title(" Simulated trades, newest first ")
        .borders(Borders::ALL);
    frame.render_widget(
        Table::new(newest, widths).header(header).block(block),
        rows[1],
    );
}
