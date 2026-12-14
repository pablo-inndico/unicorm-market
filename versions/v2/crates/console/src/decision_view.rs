//! The decision panel: one screen with what the running flow recorded.
//! Snapshot-only: every number is read by `decision_board`, none computed.
//! Every number carries its unit: USD for money, USDT for prices, bps for
//! distances (1 bp = 0.01 % of price), % for shares and vote strength.
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::decision_board::{DecisionBoard, Tally, Zone};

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
            let refill = zone.refill_share.map_or_else(
                || "never tested".to_owned(),
                |share| format!("puts back {:.0} % of hits", 100.0 * share),
            );
            format!(
                "{name} {:.1} bps away · held {} broke {} · {refill}",
                zone.distance_bps, zone.held, zone.broken
            )
        },
    )
}

pub(crate) fn clock(us: u64) -> String {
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
        Span::raw(zone("ceiling", board.ceiling.as_ref())),
    ]));
    lines.push(Line::from(vec![
        label(""),
        Span::raw(zone("floor", board.floor.as_ref())),
    ]));
    lines.extend(crate::decision_levels::lines(&board.picture, label));
    lines.extend(crate::decision_pressure::lines(board, label));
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
    let height = summary.len() as u16 + 2;
    let trades = if board.trades.is_empty() {
        0
    } else {
        (board.trades.len() as u16 + 3).min(10)
    };
    let column = |area: Rect, constraints: [Constraint; 4]| {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area)
    };
    // Wide screens: the summary and the votes side by side on top, the
    // price chart at full width below, then the trades. Narrow screens
    // stack everything.
    let (summary_at, price_at, votes_at, trades_at) = if area.width >= 150 {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(height),
                Constraint::Min(10),
                Constraint::Length(trades),
            ])
            .split(area);
        let top = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(92), Constraint::Min(40)])
            .split(rows[0]);
        (top[0], rows[1], top[1], rows[2])
    } else {
        let rows = column(
            area,
            [
                Constraint::Length(height),
                Constraint::Min(10),
                Constraint::Length(9),
                Constraint::Length(trades),
            ],
        );
        (rows[0], rows[1], rows[2], rows[3])
    };
    let name = board.folder.file_name().and_then(|n| n.to_str());
    let title = format!(" Decision · {} ", name.unwrap_or("run"));
    let block = Block::default().title(title).borders(Borders::ALL);
    frame.render_widget(Paragraph::new(summary).block(block), summary_at);
    match &board.trace_error {
        Some(error) => frame.render_widget(Paragraph::new(error.clone()), price_at),
        None => {
            crate::decision_chart_view::draw_price(frame, price_at, &board.trace);
            crate::decision_chart_view::draw_votes(frame, votes_at, &board.trace);
        }
    }
    if trades > 0 {
        crate::decision_chart_view::draw_trades(frame, trades_at, board);
    }
}
