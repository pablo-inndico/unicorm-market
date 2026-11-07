use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_runtime_core::{
    BookValidity, MarketVisualLevel, micros_to_millis_floor, micros_to_seconds, ratio_to_percent,
};

pub(crate) fn depth_line(
    side: &str,
    level: &MarketVisualLevel,
    maximum: f64,
    available_width: u16,
    color: Color,
) -> Line<'static> {
    let compact = available_width < 56;
    let base_width = if compact { 31 } else { 44 };
    let bar_width = available_width.saturating_sub(base_width).clamp(1, 14) as usize;
    let filled = if maximum > 0.0 {
        ((level.cumulative_quote / maximum) * bar_width as f64).round() as usize
    } else {
        0
    };
    let values = if compact {
        format!(
            " {side:<3} {:>9} {:>6.2} {:>8.0} ",
            format_price(level.price),
            level.quantity,
            level.cumulative_quote
        )
    } else {
        format!(
            " {side:<3} {:>11} {:>10.4} {:>14.2}  ",
            format_price(level.price),
            level.quantity,
            level.cumulative_quote
        )
    };
    Line::from(vec![
        Span::styled(values, Style::default().fg(color)),
        Span::styled(
            "█".repeat(filled.min(bar_width)),
            Style::default().fg(color),
        ),
    ])
}

pub(crate) fn state_span(state: BookValidity) -> Span<'static> {
    let color = match state {
        BookValidity::Valid => Color::Green,
        BookValidity::Stale => Color::Yellow,
        BookValidity::GapDetected | BookValidity::Unavailable => Color::Red,
    };
    Span::styled(
        format!(" {state}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )
}

pub(crate) fn label(value: &'static str) -> Span<'static> {
    Span::styled(format!(" {value}"), Style::default().fg(Color::DarkGray))
}

pub(crate) fn value(value: String) -> Span<'static> {
    Span::styled(format!(" {value}"), Style::default().fg(Color::White))
}

pub(crate) fn price(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_owned(), format_price)
}

pub(crate) fn format_price(value: f64) -> String {
    format!("{value:.2}")
}

pub(crate) fn decimal(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_owned(), |number| format!("{number:.2}"))
}

pub(crate) fn percent(value: Option<f64>) -> String {
    value
        .and_then(|number| ratio_to_percent(number).ok())
        .map_or_else(|| "—".to_owned(), |number| format!("{number:+.1}%"))
}

pub(crate) fn signed(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_owned(), |number| format!("{number:+.2} bps"))
}

pub(crate) fn duration(microseconds: u64) -> String {
    if microseconds >= 1_000_000 {
        format!("{:.2}s", micros_to_seconds(microseconds))
    } else {
        format!("{}ms", micros_to_millis_floor(microseconds))
    }
}
