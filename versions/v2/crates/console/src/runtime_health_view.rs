use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use v2_runtime_core::OperatorSnapshot;

use crate::runtime_health_latency::{compact_latency_lines, draw_latency_table};
use crate::runtime_health_queue::{compact_queue, draw_queue_cards};
use crate::tui::runtime_is_attached;

const WIDE_RUNTIME_WIDTH: u16 = 112;
const WIDE_RUNTIME_HEIGHT: u16 = 30;

pub(crate) fn draw_runtime_health_workspace(
    frame: &mut Frame,
    area: Rect,
    snapshot: &OperatorSnapshot,
) {
    if !runtime_is_attached(snapshot) {
        draw_unavailable(frame, area);
    } else if area.width < WIDE_RUNTIME_WIDTH || area.height < WIDE_RUNTIME_HEIGHT {
        draw_compact(frame, area, snapshot);
    } else {
        draw_wide(frame, area, snapshot);
    }
}

fn draw_wide(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(7),
            Constraint::Length(12),
            Constraint::Min(11),
        ])
        .split(area);
    draw_critical_path(frame, rows[0], snapshot);
    draw_latency_table(frame, rows[1], snapshot);
    draw_queue_cards(frame, rows[2], snapshot);
}

fn draw_critical_path(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let content = vec![
        Line::from(vec![
            label("Canonical revision"),
            value(snapshot.canonical_revision),
            label("    Supervision age"),
            value_with_unit(snapshot.supervision_age_us, "us"),
        ]),
        Line::from(vec![
            label("Accepted ticks     "),
            value(snapshot.ticks),
            label("    Age misses"),
            value(snapshot.deadline_misses),
        ]),
        Line::from(Span::styled(
            "  Local latency includes queues; source age includes transport/buffering + clock offset; age misses include both.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(format!(
            "  Sources futures={} spot={} OI={} · recorder run={} seg={} complete={}",
            snapshot.market_state,
            snapshot.spot_state,
            snapshot.open_interest_state,
            if snapshot.recorder_capture_run_id.is_empty() {
                "none"
            } else {
                &snapshot.recorder_capture_run_id
            },
            snapshot.recorder_active_segment_id,
            snapshot.recorder_manifest_complete,
        )),
        Line::from(format!(
            "  OI queue {}/{}  high-water={}  drops={}  backoff={} us",
            snapshot.open_interest_queue.depth,
            snapshot.open_interest_queue.capacity,
            snapshot.open_interest_queue.high_water_mark,
            snapshot.open_interest_queue.drops,
            snapshot.open_interest_backoff_us,
        )),
    ];
    frame.render_widget(
        Paragraph::new(content).block(
            Block::default()
                .title(" Critical path ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn draw_compact(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let mut lines = vec![
        Line::from(Span::styled(
            "Critical path",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(format!(
            "  rev {:>6} ticks {:>7} miss {:>4} supervise {:>7}us",
            snapshot.canonical_revision,
            snapshot.ticks,
            snapshot.deadline_misses,
            snapshot.supervision_age_us,
        )),
        Line::from(Span::styled(
            "Latency us             now     p95     p99  state",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
    ];
    lines.extend(compact_latency_lines(snapshot));
    lines.extend([
        Line::from(Span::styled(
            "Bounded downstream queues",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  Queue        state      depth  age(us) drop/coal"),
        compact_queue("Publication", snapshot.publication_queue),
        compact_queue("Persistence", snapshot.persistence_queue),
        compact_queue("Diagnostics", snapshot.diagnostics_queue),
        compact_queue("Evidence", snapshot.evidence_queue),
        compact_queue("OI source", snapshot.open_interest_queue),
        compact_queue("Recorder", snapshot.recorder_queue),
    ]);
    frame.render_widget(
        // No wrap: an overlong line must truncate, never push queue rows out of view.
        Paragraph::new(lines).block(
            Block::default()
                .title(" Runtime health · compact ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn draw_unavailable(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "RUNTIME UNAVAILABLE",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )),
            Line::from("Latency and queue health are not inferred locally."),
            Line::from("Start v2-runtime-service and attach again."),
        ])
        .block(
            Block::default()
                .title(" Runtime health ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn label(value: &'static str) -> Span<'static> {
    Span::styled(format!("  {value:<20}"), Style::default().fg(Color::Gray))
}

fn value(value: u64) -> Span<'static> {
    Span::styled(
        format!("{value:>12}"),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )
}

fn value_with_unit(value: u64, unit: &'static str) -> Span<'static> {
    Span::styled(
        format!("{value:>9} {unit:<2}"),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )
}
