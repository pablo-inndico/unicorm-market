use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    IdentityProvenance, LimitationCode, MarketFamily, SourceRoute, VenueId,
};
use v2_runtime_core::OperatorSnapshot;

mod pressure;
mod reason;
pub(super) struct RpiDepthView {
    pub(super) settings_revision: u64,
    pub(super) settings_fingerprint: u64,
    pub(super) availability: &'static str,
    pub(super) source_generation: u64,
    pub(super) age_us: Option<u64>,
    pub(super) retained_bids: usize,
    pub(super) retained_asks: usize,
    pub(super) bid_coverage_bps: u16,
    pub(super) ask_coverage_bps: u16,
    pub(super) recoveries: u64,
    pub(super) transport_failure_reason: Option<String>,
    pub(super) operational: pressure::OperationalView,
    pub(super) identity: Option<RpiDepthIdentityView>,
    pub(super) limitations: Vec<LimitationCode>,
}
pub(super) struct RpiDepthIdentityView {
    label: String,
    pub(super) pair: String,
    pub(super) last_update_id: u64,
    pub(super) apply_ordinal: u64,
    pub(super) provider_hides_crossed_levels: bool,
    pub(super) checksum: u64,
}
#[derive(Clone, Copy)]
pub(super) struct NormalDepthDisplay<'a> {
    pub(super) source: &'a str,
    pub(super) pair: &'a str,
    pub(super) generation: u64,
    pub(super) last_sequence: u64,
}
pub(super) fn parse(
    value: &str,
    expected_revision: u64,
    expected_fingerprint: u64,
) -> Result<RpiDepthView, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if !matches!((fields[0], fields.len()), ("r", 28) | ("r2", 56)) {
        return Err("invalid RPI depth row".to_owned());
    }
    let bid_coverage_bps = number(&fields, 10)?;
    let ask_coverage_bps = number(&fields, 11)?;
    if bid_coverage_bps > 0x2710 || ask_coverage_bps > 0x2710 {
        return Err("RPI depth coverage exceeds full scale".to_owned());
    }
    let identity = if flag(&fields, 16, "book presence")? {
        Some(parse_identity(&fields)?)
    } else if !fields[19].is_empty()
        || [17, 18, 20, 21, 22, 23, 24, 25, 26]
            .into_iter()
            .any(|index| fields[index] != "0")
    {
        return Err("RPI absent book carries identity".to_owned());
    } else {
        None
    };
    let (reason, codes) = fields[27].split_once('.').unwrap_or((fields[27], ""));
    flag(&fields, 7, "continuity")?;
    flag(&fields, 12, "join readiness")?;
    optional_number(&fields, 13, 14, "join skew")?;
    let result = RpiDepthView {
        settings_revision: number(&fields, 1)?,
        settings_fingerprint: number(&fields, 2)?,
        availability: ["WARMING", "READY", "STALE", "RECOVERING", "UNAVAILABLE"]
            .get(usize::from(number::<u8>(&fields, 3)?).wrapping_sub(1))
            .copied()
            .ok_or("unknown RPI depth availability")?,
        source_generation: number(&fields, 4)?,
        age_us: optional_number(&fields, 5, 6, "age")?,
        retained_bids: number(&fields, 8)?,
        retained_asks: number(&fields, 9)?,
        bid_coverage_bps,
        ask_coverage_bps,
        recoveries: number(&fields, 15)?,
        transport_failure_reason: reason::parse_failure_reason(reason)?,
        operational: pressure::parse(&fields)?,
        identity,
        limitations: parse_limitations(codes)?,
    };
    if (result.settings_revision, result.settings_fingerprint)
        != (expected_revision, expected_fingerprint)
    {
        return Err("RPI depth Settings identity mismatch".to_owned());
    }
    Ok(result)
}
fn parse_identity(fields: &[&str]) -> Result<RpiDepthIdentityView, String> {
    let venue = VenueId::from_code(number(fields, 17)?).map_err(|_| "unknown RPI venue")?;
    let family =
        MarketFamily::from_code(number(fields, 18)?).map_err(|_| "unknown RPI market family")?;
    let pair = v2_market_observation::PairIdentity::new(fields[19])
        .map_err(|_| "invalid RPI pair identity")?;
    let route = SourceRoute::from_code(number(fields, 20)?).map_err(|_| "unknown RPI route")?;
    let provenance =
        IdentityProvenance::from_code(number(fields, 21)?).map_err(|_| "unknown RPI provenance")?;
    if (venue, family, route) != (VenueId::Binance, MarketFamily::UsdM, SourceRoute::RpiDepth) {
        return Err("unsupported RPI source identity".to_owned());
    }
    let generation: u64 = number(fields, 22)?;
    let label = format!(
        "{venue:?} {family:?} provenance={} book-gen={generation}",
        provenance.code()
    );
    Ok(RpiDepthIdentityView {
        label,
        pair: pair.as_str().to_owned(),
        last_update_id: number(fields, 23)?,
        apply_ordinal: number(fields, 24)?,
        provider_hides_crossed_levels: flag(fields, 25, "crossed-level policy")?,
        checksum: number(fields, 26)?,
    })
}
pub(super) fn lines(
    width: u16,
    rpi: &RpiDepthView,
    normal: NormalDepthDisplay<'_>,
) -> Vec<Line<'static>> {
    let render = if width < 108 {
        compact_lines
    } else {
        wide_lines
    };
    render(rpi, normal)
}

pub(super) fn merge(
    width: u16,
    mut base: Vec<Line<'static>>,
    rpi: Option<RpiDepthView>,
    snapshot: &OperatorSnapshot,
) -> Vec<Line<'static>> {
    if let Some(rpi) = rpi {
        let normal = NormalDepthDisplay {
            source: &snapshot.market_source,
            pair: &snapshot.applied_pair,
            generation: snapshot.market_source_generation,
            last_sequence: snapshot.market_last_sequence,
        };
        base.splice(1..1, lines(width, &rpi, normal));
    }
    base
}

fn wide_lines(rpi: &RpiDepthView, normal: NormalDepthDisplay<'_>) -> Vec<Line<'static>> {
    let identity = rpi.identity.as_ref().map_or_else(
        || "no RPI book identity".to_owned(),
        |value| {
            format!(
                "{} pair={} last={} apply={} hidden-crossed={} checksum={}",
                value.label,
                value.pair,
                value.last_update_id,
                value.apply_ordinal,
                value.provider_hides_crossed_levels,
                value.checksum,
            )
        },
    );
    let mut lines = vec![
        Line::from(format!(
            " NORMAL L1000   source={} pair={} gen={} last={} · excludes RPI",
            normal.source, normal.pair, normal.generation, normal.last_sequence,
        )),
        Line::from(vec![
            Span::raw(" RPI-INCLUSIVE "),
            state(rpi.availability),
            Span::raw(format!(
                " {identity} · independent · NOT OVERLAY · gen={}",
                rpi.source_generation,
            )),
        ]),
        Line::from(format!(
            " RPI quality     bids/asks={}/{} coverage(bps)={}/{} age(us)={} recoveries={} {} limitation={} failure={:?}",
            rpi.retained_bids,
            rpi.retained_asks,
            rpi.bid_coverage_bps,
            rpi.ask_coverage_bps,
            optional(rpi.age_us),
            rpi.recoveries,
            rpi.operational.summary(false),
            limitation_name(rpi.limitations.first().copied()),
            rpi.transport_failure_reason.as_deref().unwrap_or("none"),
        )),
    ];
    lines.extend(rpi.operational.pressure_row(false).map(Line::from));
    lines
}

fn compact_lines(rpi: &RpiDepthView, normal: NormalDepthDisplay<'_>) -> Vec<Line<'static>> {
    let last = optional(rpi.identity.as_ref().map(|value| value.last_update_id));
    let mut lines = vec![
        Line::from(format!(
            " NORMAL L1000 {} {} g={}/u={} · excludes RPI",
            normal.source, normal.pair, normal.generation, normal.last_sequence,
        )),
        Line::from(vec![
            Span::raw(" RPI-INCLUSIVE "),
            state(rpi.availability),
            Span::raw(" independent · NOT OVERLAY"),
        ]),
        Line::from(format!(
            " g={}/u={} b/a={}/{} cov={}/{} age={} rec={} {} {} failure={:?}",
            rpi.source_generation,
            last,
            rpi.retained_bids,
            rpi.retained_asks,
            rpi.bid_coverage_bps,
            rpi.ask_coverage_bps,
            optional(rpi.age_us),
            rpi.recoveries,
            rpi.operational.summary(true),
            limitation_name(rpi.limitations.first().copied()),
            rpi.transport_failure_reason.as_deref().unwrap_or("none"),
        )),
    ];
    lines.extend(rpi.operational.pressure_row(true).map(Line::from));
    lines
}

fn state(value: &'static str) -> Span<'static> {
    let color = match value {
        "READY" => Color::Green,
        "WARMING" | "RECOVERING" => Color::Yellow,
        _ => Color::Red,
    };
    let style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    Span::styled(format!("{value:<12}"), style)
}

fn parse_limitations(value: &str) -> Result<Vec<LimitationCode>, String> {
    value
        .split('.')
        .filter(|code| !code.is_empty())
        .map(|code| {
            LimitationCode::from_code(code.parse().map_err(|_| "invalid RPI limitation")?)
                .map_err(|_| "unknown RPI limitation".to_owned())
        })
        .collect()
}

fn limitation_name(value: Option<LimitationCode>) -> &'static str {
    match value {
        None => "none",
        Some(LimitationCode::StaleInput) => "STALE_INPUT",
        Some(LimitationCode::ExcessiveJoinSkew) => "EXCESSIVE_JOIN_SKEW",
        Some(LimitationCode::SequenceGap) => "SEQUENCE_GAP",
        Some(LimitationCode::AdmissionLoss) => "ADMISSION_LOSS",
        Some(LimitationCode::RecorderLoss) => "RECORDER_LOSS",
        Some(LimitationCode::UnsupportedRoute) => "UNSUPPORTED_ROUTE",
        Some(LimitationCode::InvalidProviderValue) => "INVALID_PROVIDER_VALUE",
        Some(_) => "OTHER_LIMITATION",
    }
}

fn flag(fields: &[&str], index: usize, label: &str) -> Result<bool, String> {
    match fields.get(index).copied() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(format!("invalid RPI {label}")),
    }
}

fn optional_number(
    fields: &[&str],
    present_index: usize,
    value_index: usize,
    label: &str,
) -> Result<Option<u64>, String> {
    match (
        flag(fields, present_index, label)?,
        number(fields, value_index)?,
    ) {
        (true, value) => Ok(Some(value)),
        (false, 0) => Ok(None),
        (false, _) => Err(format!("absent RPI {label} carries a value")),
    }
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing RPI depth field")?
        .parse()
        .map_err(|_| "invalid RPI depth number".to_owned())
}

fn optional(value: Option<u64>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}
