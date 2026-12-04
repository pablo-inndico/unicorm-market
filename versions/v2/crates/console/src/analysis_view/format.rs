use super::*;
pub(super) fn panel(title: &str) -> Block<'_> {
    Block::default().borders(Borders::ALL).title(title)
}
pub(super) fn metric(k: usize) -> &'static str {
    [
        "Spread",
        "Depth imbalance",
        "Fast volatility",
        "Slow volatility",
        "Executed imbalance",
        "Liquidity change",
    ]
    .get(k)
    .copied()
    .unwrap_or("Unknown evidence")
}
pub(super) fn number(x: Option<f64>) -> String {
    x.map_or_else(|| "--".into(), |x| format!("{x:.4}"))
}
pub(super) fn state_color(s: &str) -> Color {
    match s {
        "ADVISORY" | "AVAILABLE" => Color::Green,
        "DISABLED" | "UNAVAILABLE" | "FAULT" => Color::Red,
        _ => Color::Yellow,
    }
}
pub(super) fn relation_color(s: &str) -> Color {
    match s {
        "SUPPORTING" => Color::Green,
        "CONFLICTING" => Color::Yellow,
        "UNAVAILABLE" => Color::Red,
        _ => Color::Cyan,
    }
}
pub(super) fn telemetry(v: &AnalysisAssessmentView) -> Vec<Line<'static>> {
    let Some(m) = &v.metrics else {
        return vec![
            Line::from("No analytical timing samples supplied."),
            Line::from("[ / ] pages · summary / evidence / five book views"),
        ];
    };
    let time = |x: Option<u64>| {
        x.map_or_else(
            || "--".into(),
            |v| {
                if v < 1_000 {
                    format!("{v}us")
                } else {
                    crate::market_view_format::duration(v)
                }
            },
        )
    };
    vec![
        Line::from(format!(
            "p50 {}  p95 {}  p99 {} · {} / {} samples",
            time(m.p50_us),
            time(m.p95_us),
            time(m.p99_us),
            m.readiness,
            m.samples
        )),
        Line::from(format!(
            "dispatch {} · owned {}B · coalesced {} · rejected {}",
            time(m.dispatch_age_us),
            m.owned_bytes,
            m.coalesced,
            m.rejected
        )),
        Line::from("[ / ] pages · colors show availability; no trade approval"),
    ]
}

pub(super) fn number_us(x: Option<u64>) -> String {
    x.map_or_else(|| "--".into(), |x| format!("{x}us"))
}
