//! Passive GC1 protocol view; never calculates a ratio or source authority.
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    LimitationCode as L, LimitationSet, ObservationAvailability as A, PairIdentity,
    positioning::{
        change_qualification::ChangeQualification, snapshot::GlobalAccountPublicationGate,
    },
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct PeriodView {
    pub end_us: u64,
    pub revision: u64,
    pub ratio_bits: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ChangeView {
    pub assessed_at_us: u64,
    pub generation: u64,
    pub ordinal: Option<u64>,
    pub availability: A,
    pub reason: ChangeQualification,
    pub value_bits: Option<u64>,
    pub periods: u64,
    pub previous: Option<PeriodView>,
    pub current: Option<PeriodView>,
    pub pair: String,
    pub gate: GlobalAccountPublicationGate,
}
pub(super) fn parse(
    section: &str,
    raw: &str,
    revision: u64,
    fingerprint: u64,
    published: u64,
) -> Result<ChangeView, String> {
    let f = section.split(',').collect::<Vec<_>>();
    let r = raw.split(',').collect::<Vec<_>>();
    if f.len() != 28 || f[0] != "gc1" || f[1] != "1" || r.len() != 39 || r[0] != "ga1" {
        return Err("unsupported GC1 projection".into());
    }
    let availability =
        A::from_code(u8::try_from(n(&f, 11)?).map_err(|_| "unknown GC1 availability")?)
            .map_err(|_| "unknown GC1 availability")?;
    let code = u8::try_from(n(&f, 13)?).map_err(|_| "unknown GC1 reason")?;
    let reason = ChangeQualification::from_code(code).map_err(|_| "unknown GC1 reason")?;
    let limits = LimitationSet::from_bits(n(&f, 12)?);
    let raw_limits = LimitationSet::from_bits(n(&r, 10)?);
    let previous = period(&f, 17)?;
    let current = period(&f, 21)?;
    let generation = n(&f, 5)?;
    let ordinal = if f[6] == "-" { None } else { Some(n(&f, 6)?) };
    let gate = GlobalAccountPublicationGate {
        ingress_generation: n(&f, 26)?,
        ingress_authoritative: flag(&f, 27)?,
    };
    let value = f64::from_bits(n(&f, 15)?);
    let present = flag(&f, 14)?;
    let periods = n(&f, 16)?;
    let raw_state = A::from_code(u8::try_from(n(&r, 9)?).map_err(|_| "invalid raw state")?)
        .map_err(|_| "invalid raw state")?;
    let expected = match code {
        1 => A::Authoritative,
        2 | 3 => A::Warming,
        6 => A::Stale,
        9 => raw_state,
        _ => A::Unavailable,
    };
    let required = match code {
        1 => None,
        2 | 3 => Some(L::NotComparablePeriod),
        4 => Some(L::ZeroDenominator),
        5 | 8 => Some(L::ArithmeticOverflow),
        6 => Some(L::StaleInput),
        _ => Some(L::SourceUnavailable),
    };
    let mut expected_limits = raw_limits;
    if let Some(limitation) = required {
        expected_limits.insert(limitation);
    }
    if n(&f, 2)? != revision
        || n(&f, 3)? != fingerprint
        || n(&f, 4)? != n(&r, 4)?
        || n(&f, 4)? > published
        || generation != n(&r, 5)?
        || periods != n(&r, 8)?
        || n(&f, 7)? != 6
        || n(&f, 8)? != 6
        || f[9] != "ratio"
        || n(&f, 10)? != 300_000_000
        || availability != expected
        || limits.len() != limits.iter().count()
        || limits != expected_limits
        || present != (code == 1)
        || (present && (!value.is_finite() || value < -1.0))
        || (!present && n(&f, 15)? != 0)
        || (code == 1 && raw_state != A::Authoritative)
        || (code == 9 && raw_state == A::Authoritative)
        || (raw_state != A::Authoritative
            && code != 9
            && code != 10
            && !(code == 8 && ordinal.is_none()))
        || (ordinal.is_none() && code != 8)
        || (ordinal == Some(0) && generation != 0)
        || ordinal.is_some_and(|n| {
            periods > n
                || previous.is_some_and(|p| p.revision > n)
                || current.is_some_and(|p| p.revision > n)
        })
        || (current.is_some() && (generation == 0 || periods == 0))
        || (previous.is_some() && (current.is_none() || periods < 2))
        || previous
            .zip(current)
            .is_some_and(|(p, c)| p.end_us.checked_add(300_000_000) != Some(c.end_us))
        || (code == 1
            && !previous.zip(current).is_some_and(|(p, c)| {
                p.end_us.checked_add(300_000_000) == Some(c.end_us)
                    && f64::from_bits(p.ratio_bits) > 0.0
            }))
        || (code == 2 && (previous.is_some() || current.is_none() || periods != 1))
        || (code == 3 && (previous.is_some() || current.is_none() || periods < 2))
        || (code == 4 && !previous.is_some_and(|p| f64::from_bits(p.ratio_bits) == 0.0))
        || (!gate.ingress_authoritative
            && (raw_state != A::Unavailable || !raw_limits.contains(L::AdmissionLoss)))
        || (gate.ingress_generation > generation
            && (!raw_limits.contains(L::SourceUnavailable)
                || gate.ingress_authoritative && raw_state != A::Warming))
    {
        return Err("incoherent GC1 provenance or authority".into());
    }
    match current {
        Some(c)
            if r[15] == "1"
                && c.end_us == n(&r, 20)?
                && c.ratio_bits == n(&r, 16)?
                && f[25] == r[24] =>
        {
            PairIdentity::new(f[25]).map_err(|_| "invalid GC1 pair")?;
        }
        None if r[15] == "0" && f[25] == "-" && periods == 0 && previous.is_none() => {}
        _ => return Err("GC1 current fact differs from raw".into()),
    }
    Ok(ChangeView {
        assessed_at_us: n(&f, 4)?,
        generation,
        ordinal,
        availability,
        reason,
        value_bits: present.then_some(n(&f, 15)?),
        periods,
        previous,
        current,
        pair: f[25].into(),
        gate,
    })
}
fn n(f: &[&str], i: usize) -> Result<u64, String> {
    let text = f.get(i).ok_or("missing GC1 field")?;
    let n = text.parse::<u64>().map_err(|_| "invalid GC1 integer")?;
    if n.to_string() != *text {
        return Err("noncanonical GC1 integer".into());
    }
    Ok(n)
}
fn flag(f: &[&str], i: usize) -> Result<bool, String> {
    match n(f, i)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("invalid GC1 presence".into()),
    }
}
fn period(f: &[&str], i: usize) -> Result<Option<PeriodView>, String> {
    let p = PeriodView {
        end_us: n(f, i + 1)?,
        revision: n(f, i + 2)?,
        ratio_bits: n(f, i + 3)?,
    };
    if !flag(f, i)? {
        if p.end_us != 0 || p.revision != 0 || p.ratio_bits != 0 {
            return Err("hidden GC1 period".into());
        }
        return Ok(None);
    }
    let v = f64::from_bits(p.ratio_bits);
    if p.end_us == 0 || p.revision == 0 || !v.is_finite() || v < 0.0 {
        return Err("invalid GC1 period".into());
    }
    Ok(Some(p))
}
pub(super) fn lines(width: u16, view: Option<&ChangeView>) -> Vec<Line<'static>> {
    let Some(v) = view else {
        return vec![Line::from(Span::styled(
            " Global account change: Change not published",
            Style::default().fg(Color::DarkGray),
        ))];
    };
    let color = match v.availability {
        A::Authoritative => Color::Green,
        A::Warming | A::Partial => Color::Yellow,
        _ => Color::Red,
    };
    let end = |p: Option<PeriodView>| p.map_or_else(|| "--".into(), |p| p.end_us.to_string());
    let revision =
        |p: Option<PeriodView>| p.map_or_else(|| "--".into(), |p| p.revision.to_string());
    let ratio = |p: Option<PeriodView>| number(p.map(|p| p.ratio_bits));
    let values = [
        ("Change value", number(v.value_bits), "ratio"),
        ("Readiness", format!("{:?}", v.availability), "state"),
        ("Reason", v.reason.label().into(), "quality"),
        ("Previous period", end(v.previous), "us"),
        ("Previous revision", revision(v.previous), "count"),
        ("Previous ratio", ratio(v.previous), "ratio"),
        ("Current period", end(v.current), "us"),
        ("Current revision", revision(v.current), "count"),
        ("Current ratio", ratio(v.current), "ratio"),
        ("Formula", "RatioChangeV1".into(), "version1"),
        ("Window", "300000000".into(), "us"),
        ("Assessment", v.assessed_at_us.to_string(), "us"),
        (
            "Applied input",
            v.ordinal.map_or_else(|| "--".into(), |n| n.to_string()),
            "ordinal",
        ),
    ];
    let mut rows = vec![Line::from(Span::styled(
        " Global account change · V2 derived",
        Style::default().fg(color),
    ))];
    for (label, value, unit) in values {
        rows.push(Line::from(if width >= 70 {
            format!(" {label:<22} {value:>24} {unit:<10}")
        } else {
            format!(" {label}: {value} {unit}")
        }));
    }
    rows
}
fn number(bits: Option<u64>) -> String {
    bits.map_or_else(
        || "--".into(),
        |bits| {
            let value = f64::from_bits(bits);
            let decimal = format!("{value:.4}");
            if decimal.len() <= 24 {
                decimal
            } else {
                format!("{value:.6e}")
            }
        },
    )
}
#[cfg(test)]
#[path = "positioning_change_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "positioning_change_regression_spec.rs"]
mod regression_spec;
