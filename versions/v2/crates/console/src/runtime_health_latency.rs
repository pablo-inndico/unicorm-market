use ratatui::{
    Frame,
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Row, Table},
};
use v2_runtime_core::{LatencyDistribution, LatencyReadiness, OperatorSnapshot};

pub(crate) fn draw_latency_table(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let rows = latency_rows(snapshot)
        .map(|(name, value)| latency_row(name, value))
        .collect::<Vec<_>>();
    let widths = [
        Constraint::Length(20),
        Constraint::Length(10),
        Constraint::Length(9),
        Constraint::Length(9),
        Constraint::Length(9),
        Constraint::Length(9),
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Min(11),
    ];
    let table = Table::new(rows, widths)
        .header(
            Row::new([
                "Stage", "current", "p50", "p95", "p99", "max", "samples", "window", "state",
            ])
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .column_spacing(1)
        .block(
            Block::default()
                .title(" Latency distribution · microseconds ")
                .borders(Borders::ALL),
        );
    frame.render_widget(table, area);
}

pub(crate) fn compact_latency_lines(snapshot: &OperatorSnapshot) -> Vec<Line<'static>> {
    [("Local queue/work", snapshot.canonical_processing_latency)]
        .into_iter()
        .map(|(name, value)| {
            Line::from(format!(
                "  {name:<16} {:>8} {:>8} {:>8} {:>5}/{:<5} {}",
                optional(value.current_us),
                optional(value.p95_us),
                optional(value.p99_us),
                value.count,
                value.capacity,
                value.readiness.as_str(),
            ))
        })
        .collect()
}

fn latency_rows(
    snapshot: &OperatorSnapshot,
) -> impl Iterator<Item = (&'static str, LatencyDistribution)> {
    [
        ("Futures public", snapshot.futures_public_receive_latency),
        ("Futures market", snapshot.futures_market_receive_latency),
        ("Spot receive", snapshot.spot_receive_latency),
        ("OI request headers", snapshot.open_interest_request_latency),
        ("Source age at recv", snapshot.source_receive_latency),
        ("Local queue/work", snapshot.canonical_processing_latency),
        ("Source -> canonical", snapshot.end_to_end_latency),
        ("Evidence queue/work", snapshot.evidence_processing_latency),
        ("Dataset recorder", snapshot.recorder_latency),
    ]
    .into_iter()
}

fn latency_row(name: &'static str, value: LatencyDistribution) -> Row<'static> {
    Row::new([
        name.to_owned(),
        optional(value.current_us),
        optional(value.p50_us),
        optional(value.p95_us),
        optional(value.p99_us),
        optional(value.max_us),
        value.count.to_string(),
        value.capacity.to_string(),
        value.readiness.as_str().to_owned(),
    ])
    .style(Style::default().fg(readiness_color(value.readiness)))
}

fn optional(value: Option<u64>) -> String {
    value.map_or_else(|| "—".to_owned(), |value| value.to_string())
}

fn readiness_color(value: LatencyReadiness) -> Color {
    match value {
        LatencyReadiness::Ready => Color::Green,
        LatencyReadiness::Warming => Color::Yellow,
        LatencyReadiness::ClockSkew => Color::Red,
        LatencyReadiness::NoSamples => Color::DarkGray,
    }
}
