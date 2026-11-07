use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::{
    EvidenceAuthority, EvidenceFamilySnapshot, OperatorSnapshot, bps_to_percent,
};

use crate::market_view_format::duration;

pub(crate) fn draw_market_evidence(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    if area.height < 14 || area.width < 54 {
        draw_compact(frame, area, snapshot);
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);
    let top = columns(rows[0]);
    let bottom = columns(rows[1]);
    let flow_title = format!("Executed flow · {}", snapshot.futures_market_state);
    draw_family(
        frame,
        top[0],
        &flow_title,
        &snapshot.evidence.executed_flow,
        &["signed_quote_notional", "buy_sell_imbalance"],
    );
    draw_family(
        frame,
        top[1],
        "Liquidity",
        &snapshot.evidence.liquidity,
        &["multi_level_ofi_quote", "cause_uncertainty"],
    );
    draw_family(
        frame,
        bottom[0],
        "Derivatives / forced",
        &snapshot.evidence.derivatives,
        &["mark_index_divergence_bps", "open_interest_change_bps"],
    );
    draw_family(
        frame,
        bottom[1],
        "Spot / perpetual",
        &snapshot.evidence.spot_perpetual,
        &["divergence_bps", "join_skew_us"],
    );
}

fn columns(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area)
}

fn draw_family(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    family: &EvidenceFamilySnapshot,
    metrics: &[&str],
) {
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                format!(" {:<14}", authority(family.authority)),
                authority_style(family.authority),
            ),
            Span::raw(format!(
                " age {:>8}  cov {:>4.0}%",
                duration(family.freshness_us),
                coverage_percent(family.coverage_bps)
            )),
        ]),
        Line::from(format!(" source  {}", family.source)),
        Line::from(format!(
            " quality time/sample/rank {:>4}/{:>4}/{:>4} bps",
            family.quality.temporal_coverage_bps,
            family.quality.sample_coverage_bps,
            family.quality.rank_coverage_bps
        )),
    ];
    if needs_reason(family.authority) {
        lines.push(Line::from(format!(" reason  {}", family.limitation)));
    }
    for metric_name in metrics {
        lines.push(metric_line(family, metric_name));
    }
    if area.height >= 8 && !needs_reason(family.authority) {
        lines.push(Line::from(format!(" limit   {}", family.limitation)));
    }
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(format!(" {title} "))
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn metric_line(family: &EvidenceFamilySnapshot, name: &str) -> Line<'static> {
    let (value, unit) = family.metric(name).map_or_else(
        || ("unavailable".to_owned(), String::new()),
        |metric| {
            (
                metric
                    .value
                    .map_or_else(|| "unavailable".to_owned(), |value| format!("{value:+.3}")),
                metric.unit.label().to_owned(),
            )
        },
    );
    Line::from(format!(
        " {:<24} {:>10} {}",
        display_name(name),
        value,
        unit
    ))
}

fn draw_compact(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let families = [
        ("Flow", &snapshot.evidence.executed_flow),
        ("Liquidity", &snapshot.evidence.liquidity),
        ("Derivatives", &snapshot.evidence.derivatives),
        ("Spot/perp", &snapshot.evidence.spot_perpetual),
    ];
    let lines = families
        .into_iter()
        .map(|(name, family)| {
            let mut detail = if needs_reason(family.authority) {
                format!(" · {}", family.limitation)
            } else {
                format!(
                    " age {} · cov {:.0}%",
                    duration(family.freshness_us),
                    coverage_percent(family.coverage_bps)
                )
            };
            if let Some(metric) = family.metrics.first()
                && let Some(value) = metric.value
            {
                detail.push_str(&format!(" · {value:+.2} {}", metric.unit.label()));
            }
            Line::from(vec![
                Span::raw(format!(" {name:<12}")),
                Span::styled(
                    format!("{:<14}", authority(family.authority)),
                    authority_style(family.authority),
                ),
                Span::raw(detail),
            ])
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .title(format!(
                    " Market evidence · Futures market {} ",
                    snapshot.futures_market_state
                ))
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn needs_reason(value: EvidenceAuthority) -> bool {
    value != EvidenceAuthority::Authoritative
}

fn authority(value: EvidenceAuthority) -> &'static str {
    match value {
        EvidenceAuthority::Authoritative => "ACTIVE",
        EvidenceAuthority::Warming => "WARMING",
        EvidenceAuthority::Partial => "PARTIAL",
        EvidenceAuthority::Stale => "STALE",
        EvidenceAuthority::Disagreement => "CONFLICT",
        EvidenceAuthority::Unavailable => "UNAVAILABLE",
    }
}

fn authority_style(value: EvidenceAuthority) -> Style {
    let color = match value {
        EvidenceAuthority::Authoritative => Color::Green,
        EvidenceAuthority::Warming
        | EvidenceAuthority::Partial
        | EvidenceAuthority::Disagreement => Color::Yellow,
        EvidenceAuthority::Stale | EvidenceAuthority::Unavailable => Color::Red,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn display_name(value: &str) -> String {
    value.replace('_', " ")
}

fn coverage_percent(value: u64) -> f64 {
    bps_to_percent(value as f64).expect("integer basis-point coverage is finite")
}
