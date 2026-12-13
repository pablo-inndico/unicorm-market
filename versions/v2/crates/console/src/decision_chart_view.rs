//! The charts and the trade table of the decision panel: the last hour of
//! price with its hot zones and candidates, the vote of the slow roles,
//! and the closed simulated trades.
use ratatui::{
    Frame,
    layout::{Constraint, Rect},
    style::{Color, Style},
    symbols::Marker,
    text::Span,
    widgets::{Axis, Block, Borders, Cell, Chart, Dataset, GraphType, Row, Table},
};

use crate::decision_board::{DecisionBoard, TradeRow};
use crate::decision_trace::{Mark, Points, Trace};
use crate::decision_view::clock;

fn x_axis(trace: &Trace) -> Axis<'static> {
    let first = trace.price.first().map_or(-60.0, |(x, _)| x.floor());
    Axis::default()
        .bounds([first, 0.0])
        .labels([
            Span::raw(format!("{first:.0} min")),
            Span::raw(format!("{:.0} min", first / 2.0)),
            Span::raw("now"),
        ])
        .style(Style::default().fg(Color::DarkGray))
}

fn dots<'a>(points: &'a [(f64, f64)], name: &str, color: Color, marker: Marker) -> Dataset<'a> {
    Dataset::default()
        .name(name.to_owned())
        .marker(marker)
        .graph_type(GraphType::Scatter)
        .style(Style::default().fg(color))
        .data(points)
}

fn marks(trace: &Trace, pick: impl Fn(&Mark) -> bool) -> Points {
    trace
        .marks
        .iter()
        .filter(|mark| pick(mark))
        .map(|mark| (mark.minutes, mark.mid))
        .collect()
}

/// Price in USDT with the recorded ceiling (red) and floor (green) and the
/// candidates: fusion in magenta, clock observed in cyan, clock refused grey.
pub(crate) fn draw_price(frame: &mut Frame, area: Rect, trace: &Trace) {
    let fusion = marks(trace, |mark| mark.fusion);
    let observed = marks(trace, |mark| !mark.fusion && mark.verdict == "Observed");
    let refused = marks(trace, |mark| !mark.fusion && mark.verdict != "Observed");
    let values = trace.price.iter().chain(&trace.ceiling).chain(&trace.floor);
    let (low, high) = values.fold((f64::MAX, f64::MIN), |(low, high), (_, y)| {
        (low.min(*y), high.max(*y))
    });
    let (low, high) = if low <= high {
        (low - 2.0, high + 2.0)
    } else {
        (0.0, 1.0)
    };
    let datasets = vec![
        dots(&trace.ceiling, "ceiling", Color::Red, Marker::Dot),
        dots(&trace.floor, "floor", Color::Green, Marker::Dot),
        Dataset::default()
            .name("price")
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::default().fg(Color::White))
            .data(&trace.price),
        dots(&refused, "clock refused", Color::DarkGray, Marker::Dot),
        dots(&observed, "clock observed", Color::Cyan, Marker::Block),
        dots(&fusion, "fusion", Color::Magenta, Marker::Block),
    ];
    let y = Axis::default()
        .bounds([low, high])
        .labels([
            Span::raw(format!("{low:.0}")),
            Span::raw(format!("{:.0}", (low + high) / 2.0)),
            Span::raw(format!("{high:.0}")),
        ])
        .style(Style::default().fg(Color::DarkGray));
    let block = Block::default()
        .title(" Last hour · price USDT (white) · hot zones: ceiling red, floor green · candidates: fusion magenta, clock observed cyan, clock refused grey ")
        .borders(Borders::ALL);
    let chart = Chart::new(datasets)
        .block(block)
        .x_axis(x_axis(trace))
        .y_axis(y)
        .legend_position(None);
    frame.render_widget(chart, area);
}

/// The recorded vote of thesis and the context rungs, in % of a full vote.
pub(crate) fn draw_votes(frame: &mut Frame, area: Rect, trace: &Trace) {
    let colors = [Color::Blue, Color::Yellow, Color::Green, Color::Red];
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
        .title(" Vote, % of full, up above 0 · thesis blue, ctx short yellow, ctx mid green, ctx long red ")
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
