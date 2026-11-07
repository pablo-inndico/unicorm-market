use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};
use v2_runtime_core::OperatorSnapshot;

pub(crate) fn snapshot_is_live(snapshot: &OperatorSnapshot) -> bool {
    snapshot.market_source == "binance-public-futures" && snapshot.market_events > 0
}

pub(crate) fn runtime_is_attached(snapshot: &OperatorSnapshot) -> bool {
    !snapshot.status.starts_with("runtime unavailable")
}

pub(crate) fn status_span(prefix: &str, status: &str) -> Span<'static> {
    Span::styled(
        format!("{prefix}{status}"),
        Style::default()
            .fg(status_color(status))
            .add_modifier(Modifier::BOLD),
    )
}

fn status_color(status: &str) -> Color {
    match status {
        "VALID" | "HEALTHY" | "LIVE PUBLIC" | "RUNTIME ATTACHED" | "OPEN / LOCKED" => Color::Green,
        "STALE" | "RECOVERING" | "DEGRADED" | "CLOSED" => Color::Yellow,
        "INVALID"
        | "GAP_DETECTED"
        | "UNAVAILABLE"
        | "OFFLINE"
        | "RUNTIME UNAVAILABLE"
        | "SATURATED" => Color::Red,
        _ => Color::Gray,
    }
}
