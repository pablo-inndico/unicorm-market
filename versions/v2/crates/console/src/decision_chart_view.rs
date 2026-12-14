//! The charts and the trade table of the decision panel: the last hour of
//! price with its hot zones and candidates, the vote of the slow roles,
//! and the closed simulated trades.
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        Axis, Block, Borders, Cell, Chart, Dataset, GraphType, Paragraph, Row, Table,
        canvas::{Canvas, Line as CanvasLine, Points as CanvasPoints},
    },
};

use crate::decision_board::{DecisionBoard, TradeRow};
use crate::decision_trace::{Mark, Trace};
use crate::decision_view::clock;

/// One legend entry: the glyph in its colour, then its meaning.
fn entry(glyph: &'static str, color: Color, meaning: &'static str) -> [Span<'static>; 2] {
    [
        Span::styled(glyph, Style::default().fg(color)),
        Span::raw(format!(" {meaning}   ")),
    ]
}

fn legend(entries: &[(&'static str, Color, &'static str)]) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (glyph, color, meaning) in entries {
        spans.extend(entry(glyph, *color, meaning));
    }
    Line::from(spans)
}

fn first_minute(trace: &Trace) -> f64 {
    trace.price.first().map_or(-60.0, |(x, _)| x.floor())
}

fn x_axis(trace: &Trace) -> Axis<'static> {
    let first = first_minute(trace);
    Axis::default()
        .bounds([first, 0.0])
        .labels([
            Span::raw(format!("{first:.0} min")),
            Span::raw(format!("{:.0} min", first / 2.0)),
            Span::raw("now"),
        ])
        .style(Style::default().fg(Color::DarkGray))
}

/// The glyph and colour of a candidate: fusion magenta, clock observed
/// cyan, both ▲ for long and ▼ for short; clock refused a grey ×; the
/// shadow position a yellow arrow where it opened and a red ✖ where it
/// closed.
fn glyph(mark: &Mark) -> (&'static str, Color) {
    let arrow = if mark.short { "▼" } else { "▲" };
    if mark.position {
        if mark.verdict == "Closed" {
            ("✖", Color::Red)
        } else {
            (arrow, Color::Yellow)
        }
    } else if mark.fusion {
        (arrow, Color::Magenta)
    } else if mark.verdict == "Observed" {
        (arrow, Color::Cyan)
    } else {
        ("×", Color::DarkGray)
    }
}

fn split(area: Rect, direction: Direction, constraints: [Constraint; 2]) -> [Rect; 2] {
    let parts = Layout::default()
        .direction(direction)
        .constraints(constraints)
        .split(area);
    [parts[0], parts[1]]
}

/// Price in USDT with the recorded ceiling and floor and every candidate,
/// with a legend of glyphs at the bottom.
pub(crate) fn draw_price(frame: &mut Frame, area: Rect, trace: &Trace) {
    let values = trace.price.iter().chain(&trace.ceiling).chain(&trace.floor);
    let (low, high) = values.fold((f64::MAX, f64::MIN), |(low, high), (_, y)| {
        (low.min(*y), high.max(*y))
    });
    let (low, high) = if low <= high {
        (low - 2.0, high + 2.0)
    } else {
        (0.0, 1.0)
    };
    let block = Block::default()
        .title(" Last hour · price USDT ")
        .title_bottom(legend(&[
            ("━", Color::White, "price"),
            ("•", Color::Red, "ceiling zone"),
            ("•", Color::Green, "floor zone"),
            ("▲", Color::Magenta, "fusion long"),
            ("▼", Color::Magenta, "fusion short"),
            ("▲▼", Color::Cyan, "clock observed"),
            ("×", Color::DarkGray, "clock refused"),
            ("▲▼", Color::Yellow, "shadow entry"),
            ("✖", Color::Red, "shadow exit"),
        ]))
        .borders(Borders::ALL);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [plot, times] = split(
        inner,
        Direction::Vertical,
        [Constraint::Min(1), Constraint::Length(1)],
    );
    let [prices, plot] = split(
        plot,
        Direction::Horizontal,
        [Constraint::Length(7), Constraint::Min(1)],
    );
    let gray = Style::default().fg(Color::DarkGray);
    let mut labels = vec![Line::raw(format!("{high:.0}"))];
    let gap = usize::from(prices.height.saturating_sub(3) / 2);
    labels.extend(std::iter::repeat_n(Line::raw(""), gap));
    labels.push(Line::raw(format!("{:.0}", (low + high) / 2.0)));
    labels.extend(std::iter::repeat_n(
        Line::raw(""),
        usize::from(prices.height.saturating_sub(3)) - gap,
    ));
    labels.push(Line::raw(format!("{low:.0}")));
    frame.render_widget(Paragraph::new(labels).style(gray), prices);
    let first = first_minute(trace);
    let [_, times] = split(
        times,
        Direction::Horizontal,
        [Constraint::Length(7), Constraint::Min(1)],
    );
    let time_labels = Line::from(vec![
        Span::raw(format!("{first:.0} min")),
        Span::raw(" ".repeat(usize::from(times.width).saturating_sub(18) / 2)),
        Span::raw(format!("{:.0} min", first / 2.0)),
    ]);
    frame.render_widget(Paragraph::new(time_labels).style(gray), times);
    frame.render_widget(
        Paragraph::new("now")
            .style(gray)
            .alignment(Alignment::Right),
        times,
    );
    let canvas = Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([first, 0.0])
        .y_bounds([low, high])
        .paint(|ctx| {
            ctx.draw(&CanvasPoints {
                coords: &trace.ceiling,
                color: Color::Red,
            });
            ctx.draw(&CanvasPoints {
                coords: &trace.floor,
                color: Color::Green,
            });
            for pair in trace.price.windows(2) {
                let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                ctx.draw(&CanvasLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    color: Color::White,
                });
            }
            for trip in &trace.trips {
                let ((x1, y1), (x2, y2)) = (trip.from, trip.to);
                let color = match trip.gain {
                    Some(true) => Color::Green,
                    Some(false) => Color::Red,
                    None => Color::Yellow,
                };
                ctx.draw(&CanvasLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    color,
                });
            }
            ctx.layer();
            for mark in &trace.marks {
                let (text, color) = glyph(mark);
                ctx.print(
                    mark.minutes,
                    mark.mid,
                    Span::styled(text, Style::default().fg(color)),
                );
            }
        });
    frame.render_widget(canvas, plot);
}

/// The recorded vote of thesis and the context rungs, in % of a full vote.
pub(crate) fn draw_votes(frame: &mut Frame, area: Rect, trace: &Trace) {
    let colors = [Color::Blue, Color::Yellow, Color::Green, Color::LightRed];
    let datasets: Vec<Dataset> = trace
        .votes
        .iter()
        .zip(colors)
        .map(|((name, points), color)| {
            Dataset::default()
                .name(*name)
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(color))
                .data(points)
        })
        .collect();
    let y = Axis::default()
        .bounds([-100.0, 100.0])
        .labels([Span::raw("-100 %"), Span::raw("0 %"), Span::raw("+100 %")])
        .style(Style::default().fg(Color::DarkGray));
    let block = Block::default()
        .title(" Vote, % of full vote · above 0 = up, below 0 = down ")
        .title_bottom(legend(&[
            ("━", Color::Blue, "thesis 10m"),
            ("━", Color::Yellow, "context short"),
            ("━", Color::Green, "context mid"),
            ("━", Color::LightRed, "context long"),
        ]))
        .borders(Borders::ALL);
    let chart = Chart::new(datasets)
        .block(block)
        .x_axis(x_axis(trace))
        .y_axis(y)
        .legend_position(None);
    frame.render_widget(chart, area);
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

/// The closed simulated trades, newest first.
pub(crate) fn draw_trades(frame: &mut Frame, area: Rect, board: &DecisionBoard) {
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
    frame.render_widget(Table::new(newest, widths).header(header).block(block), area);
}
