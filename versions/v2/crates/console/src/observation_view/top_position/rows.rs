//! Passive F3 table over the validated external read model.
use super::*;
fn status(a: A) -> (&'static str, Color) {
    match a {
        A::Authoritative => ("AVAILABLE", Color::Green),
        A::Warming => ("WARMING", Color::Yellow),
        A::Partial => ("PARTIAL", Color::Yellow),
        A::Stale => ("STALE", Color::Red),
        A::Unavailable => ("UNAVAILABLE", Color::Red),
    }
}
fn number(v: f64) -> String {
    let s = format!("{v:.4}");
    if s.len() > 24 { format!("{v:.6e}") } else { s }
}
fn row(width: u16, label: &str, value: &str, unit: &str) -> Line<'static> {
    Line::from(if width >= 80 {
        format!(" {label:<22} {value:>43} {unit:<11}")
    } else {
        format!(" {label}: {value} {unit}")
    })
}
pub(in crate::observation_view) fn lines(width: u16, v: &TopPositionView) -> Vec<Line<'static>> {
    let (state, color) = status(v.availability);
    let access = if v.blocked {
        if v.origin.is_some() {
            "AccessRejected"
        } else {
            "Access origin unavailable"
        }
    } else if v.quality == Some(K::MissingCredential) {
        "MissingCredential"
    } else {
        ""
    };
    let mut out = vec![
        Line::from(Span::styled(
            format!(" Top trader positions | {state} | {access}"),
            Style::default().fg(color),
        )),
        Line::from(" Binance USD-M | top 20% margin cohort | position-weighted aggregate"),
        row(width, "FIELD", "VALUE", "UNIT"),
        row(width, "Pair", &v.pair, "symbol"),
        row(
            width,
            "Source generation",
            &v.generation.to_string(),
            "count",
        ),
    ];
    for (i, label, unit) in [
        (0, "Long / short ratio", "ratio"),
        (1, "Long positions", "fraction"),
        (2, "Short positions", "fraction"),
    ] {
        out.push(row(
            width,
            label,
            &v.values.map_or_else(|| "--".into(), |x| number(x[i])),
            unit,
        ));
    }
    let change = v.change.map_or_else(
        || format!("-- ({})", status(v.change_availability).0),
        number,
    );
    out.push(row(width, "V2 relative change", &change, "ratio"));
    out.push(row(
        width,
        "Provider / receipt age",
        &format!(
            "{} / {}",
            v.provider_age
                .map_or_else(|| "--".into(), |n| n.to_string()),
            v.receipt_age.map_or_else(|| "--".into(), |n| n.to_string())
        ),
        "us",
    ));
    out.push(row(
        width,
        "Period / distinct",
        &format!("{} / {}", v.period, v.periods),
        "us / count",
    ));
    out.push(row(
        width,
        "Last quality",
        &v.quality.map_or_else(|| "--".into(), |q| format!("{q:?}")),
        "metadata",
    ));
    out.push(row(
        width,
        "Settings revision",
        &v.revision.to_string(),
        "identity",
    ));
    out.push(row(
        width,
        "Settings fingerprint",
        &v.fingerprint.to_string(),
        "opaque hash",
    ));
    if let Some((revision, fingerprint, request, generation)) = v.origin {
        out.push(row(
            width,
            "Origin settings",
            &format!("{revision} / {fingerprint}"),
            "observed",
        ));
        out.push(row(
            width,
            "Origin request / gen",
            &format!("{request} / {generation}"),
            "ord / gen",
        ));
    }
    out
}
