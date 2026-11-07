//! Passive F1 read model. No source, market state or authority is calculated here.
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    LimitationCode, LimitationSet, ObservationAvailability as A, PairIdentity,
    positioning::{GLOBAL_ACCOUNT_PERIOD_US, quality::GlobalAccountQualityKind as K},
};
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GlobalAccountView {
    pub(super) generation: u64,
    pub(super) availability: A,
    pub(super) values: Option<[f64; 3]>,
    pub(super) provider_age_us: Option<u64>,
    pub(super) receipt_age_us: Option<u64>,
    pub(super) quality_age_us: Option<u64>,
    pub(super) receipts: u64,
    pub(super) periods: u64,
    pub(super) request: u64,
    pub(super) pair: String,
    pub(super) quality: Option<K>,
    pub(super) unknown: u64,
    pub(super) limitations: Vec<u16>,
    pub(super) telemetry: Option<[u64; 8]>,
}
/// Validate a versioned wire projection, retaining all supplied runtime values.
pub(super) fn parse(
    section: &str,
    revision: u64,
    fingerprint: u64,
) -> Result<GlobalAccountView, String> {
    let f = section.split(',').collect::<Vec<_>>();
    if f.len() != 39 || f[0] != "ga1" || f[1] != "1" {
        return Err("unsupported global-account section".into());
    }
    if n::<u64>(&f, 2)? != revision || n::<u64>(&f, 3)? != fingerprint {
        return Err("global-account Settings mismatch".into());
    }
    let assessed = n::<u64>(&f, 4)?;
    let generation = n::<u64>(&f, 5)?;
    let request = n::<u64>(&f, 6)?;
    let receipts = n::<u64>(&f, 7)?;
    let periods = n::<u64>(&f, 8)?;
    let availability =
        A::from_code(n(&f, 9)?).map_err(|_| "invalid global-account availability")?;
    let limits = LimitationSet::from_bits(n(&f, 10)?);
    if limits.len() != limits.iter().count() {
        return Err("unknown global-account limitation".into());
    }
    let provider_age_us = optional(&f, 11)?;
    let receipt_age_us = optional(&f, 12)?;
    let quality_age_us = optional(&f, 13)?;
    let unknown = n::<u64>(&f, 14)?;
    let values = if flag(&f, 15)? {
        let values = [
            f64::from_bits(n(&f, 16)?),
            f64::from_bits(n(&f, 17)?),
            f64::from_bits(n(&f, 18)?),
        ];
        let (period, end, received, started, ordinal) = (
            n::<u64>(&f, 19)?,
            n::<u64>(&f, 20)?,
            n::<u64>(&f, 21)?,
            n::<u64>(&f, 22)?,
            n::<u64>(&f, 23)?,
        );
        PairIdentity::new(f[24]).map_err(|_| "invalid global-account pair")?;
        if !values[0].is_finite()
            || values[0] < 0.0
            || !values[1..]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            || period != GLOBAL_ACCOUNT_PERIOD_US
            || end == 0
            || started == 0
            || end > received
            || started > received
            || ordinal == 0
            || ordinal > request
            || generation == 0
            || receipts == 0
            || assessed.checked_sub(end) != provider_age_us
            || assessed.checked_sub(received) != receipt_age_us
        {
            return Err("invalid global-account provider projection".into());
        }
        Some(values)
    } else {
        if f[16..24].iter().any(|v| *v != "0")
            || f[24] != "-"
            || provider_age_us.is_some()
            || receipt_age_us.is_some()
            || availability == A::Authoritative
        {
            return Err("hidden global-account values".into());
        }
        None
    };
    let quality = if flag(&f, 25)? {
        let kind = K::from_code(n(&f, 26)?).map_err(|_| "unknown global-account quality")?;
        if generation == 0
            || n::<u64>(&f, 27)? == 0
            || n::<u64>(&f, 28)? == 0
            || optional(&f, 29)? == Some(0)
            || assessed.checked_sub(n(&f, 28)?) != quality_age_us
        {
            return Err("invalid global-account assessment".into());
        }
        Some(kind)
    } else {
        if f[26..29].iter().any(|v| *v != "0") || f[29] != "-" || quality_age_us.is_some() {
            return Err("hidden global-account quality".into());
        }
        None
    };
    let telemetry = if flag(&f, 30)? {
        if quality.is_none() {
            return Err("global-account telemetry without assessment".into());
        }
        let mut t = [0u64; 8];
        for (i, v) in t.iter_mut().enumerate() {
            *v = n(&f, 31 + i)?;
        }
        if t[6] == 0 || t[2] > t[3] || t[3] > t[6] || t[7] != t[0] || t[1] > t[0] || t[4] > t[0] {
            return Err("invalid global-account queue telemetry".into());
        }
        Some(t)
    } else {
        if f[31..].iter().any(|v| *v != "0") {
            return Err("hidden global-account telemetry".into());
        }
        None
    };
    if periods > receipts || assessed == 0 {
        return Err("invalid global-account counters or clock".into());
    }
    Ok(GlobalAccountView {
        generation,
        availability,
        values,
        provider_age_us,
        receipt_age_us,
        quality_age_us,
        receipts,
        periods,
        request,
        pair: f[24].into(),
        quality,
        unknown,
        limitations: limits.iter().map(|c| c.code()).collect(),
        telemetry,
    })
}
fn n<T: std::str::FromStr>(f: &[&str], i: usize) -> Result<T, String> {
    f[i].parse()
        .map_err(|_| "invalid global-account number".into())
}
fn optional(f: &[&str], i: usize) -> Result<Option<u64>, String> {
    if f[i] == "-" {
        Ok(None)
    } else {
        n(f, i).map(Some)
    }
}
fn flag(f: &[&str], i: usize) -> Result<bool, String> {
    match f[i] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid global-account presence".into()),
    }
}

pub(super) fn lines(width: u16, view: &GlobalAccountView) -> Vec<Line<'static>> {
    let (status, color) = match view.availability {
        A::Warming => ("WARMING", Color::Yellow),
        A::Authoritative => ("AVAILABLE", Color::Green),
        A::Partial => ("PARTIAL", Color::Yellow),
        A::Stale => ("STALE", Color::Red),
        A::Unavailable => ("UNAVAILABLE", Color::Red),
    };
    let mut lines = vec![
        Line::from(Span::styled(
            format!(" Global accounts · Binance USD-M · {status}"),
            Style::default().fg(color),
        )),
        row(width, "FIELD", "VALUE", "UNIT"),
        row(width, "Pair", &view.pair, "symbol"),
    ];
    for (i, label, unit) in [
        (0, "Long / short ratio", "ratio"),
        (1, "Long accounts", "fraction"),
        (2, "Short accounts", "fraction"),
    ] {
        let value = view
            .values
            .map_or_else(|| "--".into(), |v| format!("{:.4}", v[i]));
        lines.push(row(width, label, &value, unit));
    }
    for (label, age) in [
        ("Provider age", view.provider_age_us),
        ("Receipt age", view.receipt_age_us),
        ("Assessment age", view.quality_age_us),
    ] {
        lines.push(row(
            width,
            label,
            &age.map_or_else(|| "--".into(), |v| v.to_string()),
            "us",
        ));
    }
    lines.push(row(
        width,
        "Receipts / periods",
        &format!("{} / {}", view.receipts, view.periods),
        "count",
    ));
    lines.push(row(
        width,
        "Local request",
        &view.request.to_string(),
        "ordinal",
    ));
    lines.push(row(
        width,
        "Generation",
        &view.generation.to_string(),
        "count",
    ));
    lines.push(row(
        width,
        "Last assessment",
        &view
            .quality
            .map_or_else(|| "--".into(), |k| format!("{k:?}")),
        "quality",
    ));
    if let Some(t) = view.telemetry {
        lines.push(row(width, "Sampler requests", &t[0].to_string(), "count"));
        lines.push(row(
            width,
            "Sampler queue",
            &format!("{} / {}", t[2], t[6]),
            "items",
        ));
        lines.push(row(width, "Rate limits", &t[1].to_string(), "count"));
        lines.push(row(width, "Retry backoff", &t[5].to_string(), "us"));
    }
    if view.unknown > 0 {
        lines.push(row(
            width,
            "Unknown lineage",
            &view.unknown.to_string(),
            "count",
        ));
    }
    if !view.limitations.is_empty() {
        let reasons = view
            .limitations
            .iter()
            .filter_map(|c| LimitationCode::from_code(*c).ok())
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(Line::from(format!(" Limitations: {reasons}")));
    }
    lines
}
fn row(width: u16, label: &str, value: &str, unit: &str) -> Line<'static> {
    Line::from(if width >= 70 {
        format!(" {label:<22} {value:>24} {unit:<10}")
    } else {
        format!(" {label}: {value} {unit}")
    })
}
#[cfg(test)]
#[path = "positioning_spec.rs"]
mod spec;
