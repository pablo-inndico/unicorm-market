use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph, Wrap},
};
use v2_runtime_core::{OperatorSnapshot, QueueSnapshot, QueueStatus};

pub(crate) fn draw_queue_cards(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let boundary = Block::default()
        .title(" Bounded downstream queues · pressure never blocks the critical path ")
        .borders(Borders::ALL);
    let inner = boundary.inner(area);
    frame.render_widget(boundary, area);
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(20),
            Constraint::Percentage(20),
            Constraint::Percentage(20),
            Constraint::Percentage(20),
            Constraint::Percentage(20),
        ])
        .split(inner);
    draw_queue_card(
        frame,
        columns[0],
        "Publication",
        "latest operator state",
        snapshot.publication_queue,
    );
    draw_queue_card(
        frame,
        columns[1],
        "Persistence",
        "durable audit work",
        snapshot.persistence_queue,
    );
    draw_queue_card(
        frame,
        columns[2],
        "Diagnostics",
        "secondary telemetry",
        snapshot.diagnostics_queue,
    );
    draw_queue_card(
        frame,
        columns[3],
        "Evidence",
        "post-canonical analysis",
        snapshot.evidence_queue,
    );
    draw_queue_card(
        frame,
        columns[4],
        "Recorder",
        "research Parquet output",
        snapshot.recorder_queue,
    );
}

fn draw_queue_card(
    frame: &mut Frame,
    area: Rect,
    name: &'static str,
    role: &'static str,
    queue: QueueSnapshot,
) {
    let block = Block::default()
        .title(format!(" {name} "))
        .borders(Borders::ALL);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(5)])
        .split(inner);
    let (status, color) = queue_state(queue.status());
    frame.render_widget(
        Gauge::default()
            .ratio(queue_ratio(queue))
            .label(format!("{status}  {}/{}", queue.depth, queue.capacity))
            .gauge_style(Style::default().fg(color).bg(Color::Black)),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(role, Style::default().fg(Color::DarkGray))),
            metric_line(
                "High-water",
                format!("{}/{}", queue.high_water_mark, queue.capacity),
            ),
            metric_line("Oldest age", format!("{} us", queue.oldest_age_us)),
            metric_pair("Dropped", queue.drops, "Coalesced", queue.coalesced),
        ])
        .wrap(Wrap { trim: true }),
        rows[1],
    );
}

pub(crate) fn compact_queue(name: &str, queue: QueueSnapshot) -> Line<'static> {
    let (status, _) = queue_state(queue.status());
    Line::from(format!(
        "  {name:<12} {status:<9} {:>3}/{:<3} {:>7} {:>4}/{:<4}",
        queue.depth, queue.capacity, queue.oldest_age_us, queue.drops, queue.coalesced
    ))
}

fn queue_ratio(queue: QueueSnapshot) -> f64 {
    if queue.capacity == 0 {
        0.0
    } else {
        (queue.depth as f64 / queue.capacity as f64).clamp(0.0, 1.0)
    }
}

fn queue_state(status: QueueStatus) -> (&'static str, Color) {
    match status {
        QueueStatus::Healthy => ("HEALTHY", Color::Green),
        QueueStatus::Degraded => ("DEGRADED", Color::Yellow),
        QueueStatus::Saturated => ("SATURATED", Color::Red),
    }
}

fn metric_line(label: &'static str, value: String) -> Line<'static> {
    Line::from(format!("{label:<12} {value:>12}"))
}

fn metric_pair(
    left: &'static str,
    left_value: u64,
    right: &'static str,
    right_value: u64,
) -> Line<'static> {
    Line::from(format!(
        "{left:<9} {left_value:>5}  {right:<9} {right_value:>5}"
    ))
}
