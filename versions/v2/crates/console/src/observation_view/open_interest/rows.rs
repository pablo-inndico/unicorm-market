use super::super::reference::limitation_name;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_market_observation::LimitationCode;
use v2_runtime_core::micros_to_millis_floor;

use super::{MetricRow, OpenInterestView};

pub(super) fn lines(view: &OpenInterestView) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        " OPEN INTEREST · ONLINE + DATASET-ONLY HISTORY",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ))];
    lines.push(match &view.current {
        Some(row) => Line::from(format!(
            " Current provider     {:>14.4} {:<12} age {:>8} ms   cadence {:>8}/{:>8} ms   gen/seq {}/{}{}   limits {}",
            row.value,
            "compat.base",
            micros_to_millis_floor(row.age_us),
            micros_to_millis_floor(row.observed_cadence_us),
            micros_to_millis_floor(row.requested_cadence_us),
            row.generation,
            row.sequence,
            if row.rate_limited { "   RATE LIMITED" } else { "" },
            codes(&row.limitations),
        )),
        None => Line::from(vec![
            Span::raw(" Current provider     no accepted sample · "),
            state(&format!("source {}", view.current_quality.availability), view.current_quality.availability),
        ]),
    });
    lines.push(Line::from(vec![Span::styled(format!(
        " Current source       {:<13} samples {:>6}   drops {:>5}   rate limits {:>4}   failures {:>4}   queue {:>3}/{:<3}   backoff {:>8} ms   limits {}",
        view.current_quality.availability,
        view.current_quality.samples,
        view.current_quality.drops,
        view.current_quality.rate_limits,
        view.current_quality.failures,
        view.current_quality.queue_depth,
        view.current_quality.queue_capacity,
        micros_to_millis_floor(view.current_quality.backoff_us),
        codes(&view.current_quality.limitations),
    ), state_style(view.current_quality.availability))]));
    lines.push(Line::from(format!(
        " History source      requests {:>6}   limits {:>4}   dropped rows {:>5}   queue {:>3}/hwm {:<3}   backoff {:>8} ms   source limits {}",
        view.history.requests,
        view.history.rate_limits,
        view.history.source_dropped,
        view.history.queue_depth,
        view.history.queue_high_water,
        micros_to_millis_floor(view.history.backoff_us),
        codes(&view.history.source_limitations),
    )));
    lines.push(metric_line("Relative change", &view.relative));
    lines.push(metric_line("V2 marked amount", &view.marked));
    lines.push(Line::from(vec![Span::styled(format!(
        " History summary     {:<13} source gen {:>3}   received {:>6}   persisted {:>6}   lost {:>5}   late {:>5}   age {:>8} ms   cadence {:>8} ms   readiness limits {}",
        if view.history.enabled { view.history.availability } else { "DISABLED" },
        view.history.generation,
        view.history.received,
        view.history.persisted,
        view.history.lost,
        view.history.late,
        micros_to_millis_floor(view.history.age_us),
        micros_to_millis_floor(view.history.observed_cadence_us),
        codes(&view.history.limitations),
    ), state_style(if view.history.enabled { view.history.availability } else { "DISABLED" }))]));
    lines.extend(super::dataset::lines(view.dataset.as_ref()));
    lines.push(Line::from(format!(
        " History audit       duplicate {:>6}   changed {:>6}   regression {:>6}   settings mismatch {:>6}",
        view.history.duplicate_rows,
        view.history.changed_tuple_rows,
        view.history.temporal_regression_rows,
        view.history.settings_mismatch_rows,
    )));
    lines
}

fn metric_line(label: &str, row: &MetricRow) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!(
            " {:<20} {:>14} {:<12} age {:>8} ms   ",
            label,
            row.value
                .map_or_else(|| "-".to_owned(), |value| format!("{value:.6}")),
            row.unit.label(),
            micros_to_millis_floor(row.age_us)
        )),
        state(row.availability, row.availability),
        Span::raw(format!("   limits {}", codes(&row.limitations))),
    ])
}

fn state(text: &str, availability: &str) -> Span<'static> {
    Span::styled(text.to_owned(), state_style(availability))
}

fn state_style(availability: &str) -> Style {
    let color = match availability {
        "AUTHORITATIVE" => Color::Green,
        "UNAVAILABLE" => Color::Red,
        "DISABLED" => Color::DarkGray,
        _ => Color::Yellow,
    };
    Style::default().fg(color)
}

fn codes(values: &[u16]) -> String {
    if values.is_empty() {
        return "none".to_owned();
    }
    values
        .iter()
        .map(|code| {
            let label = LimitationCode::from_code(*code)
                .map(limitation_name)
                .unwrap_or("Unknown limitation");
            format!("{code} {label}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}
