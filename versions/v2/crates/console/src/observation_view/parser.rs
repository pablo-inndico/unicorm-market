use super::{frame, liquidation, model, open_interest, positioning, reference, rpi_depth};
use model::{
    ObservationCoverageRow, ObservationFamilyRow, ObservationMetricRow, ObservationSourceRow,
    ObservationViewSnapshot,
};
use v2_market_observation::ObservationFamily;

pub(super) type DecodedOperatorView = (
    ObservationViewSnapshot,
    Option<rpi_depth::RpiDepthView>,
    Option<model::ReferenceView>,
    Option<open_interest::OpenInterestView>,
);

pub(super) fn decode_operator_view(value: &str) -> Result<DecodedOperatorView, String> {
    let payload = frame::decode(value)?;
    let text = std::str::from_utf8(&payload).map_err(|_| "appendix payload is not UTF-8")?;
    let mut sections = text.split(';');
    let header = sections
        .next()
        .ok_or("missing appendix header")?
        .split(',')
        .collect::<Vec<_>>();
    if header.len() != 5 || header[0] != "1" {
        return Err("unsupported observation appendix payload".to_owned());
    }
    let mut snapshot = ObservationViewSnapshot {
        top_account: None,
        top_position: None,
        schema_version: number(&header, 1)?,
        settings_revision: number(&header, 2)?,
        settings_fingerprint: number(&header, 3)?,
        published_at_us: number(&header, 4)?,
        families: Vec::new(),
        sources: Vec::new(),
        coverage: Vec::new(),
        metrics: Vec::new(),
        liquidation: None,
        global_account: None,
        global_account_change: None,
    };
    let mut rpi = None;
    let mut reference = None;
    let mut open_interest = None;
    let (mut raw_global, mut change_global) = (None, None);
    for section in sections {
        match section.split(',').next() {
            Some("ta1") if snapshot.top_account.is_none() => {
                snapshot.top_account = Some(super::top_account::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                    snapshot.published_at_us,
                )?);
            }
            Some("tp1") if snapshot.top_position.is_none() => {
                snapshot.top_position = Some(super::top_position::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                    snapshot.published_at_us,
                )?);
            }
            Some("f") => snapshot.families.push(parse_family(section)?),
            Some("s") => snapshot.sources.push(parse_source(section)?),
            Some("c") => snapshot.coverage.push(parse_coverage(section)?),
            Some("m") => snapshot.metrics.push(parse_metric(section)?),
            Some("r" | "r2") if rpi.is_none() => {
                rpi = Some(rpi_depth::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                )?)
            }
            Some("ref1") if reference.is_none() => {
                reference = Some(reference::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                )?)
            }
            Some("oi1") if open_interest.is_none() => {
                open_interest = Some(open_interest::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                )?)
            }
            Some("liq1") if snapshot.liquidation.is_none() => {
                snapshot.liquidation = Some(liquidation::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                    snapshot.published_at_us,
                )?);
            }
            Some("ga1") if snapshot.global_account.is_none() => {
                raw_global = Some(section);
                snapshot.global_account = Some(positioning::parse(
                    section,
                    snapshot.settings_revision,
                    snapshot.settings_fingerprint,
                )?);
            }
            Some("gc1") if change_global.is_none() => change_global = Some(section),
            _ => return Err("unknown observation appendix section".to_owned()),
        }
    }
    if let Some(section) = change_global {
        snapshot.global_account_change = Some(super::positioning_change::parse(
            section,
            raw_global.ok_or("orphan GC1 section")?,
            snapshot.settings_revision,
            snapshot.settings_fingerprint,
            snapshot.published_at_us,
        )?);
    }
    if snapshot.sources.iter().any(|source| {
        source.settings_revision != snapshot.settings_revision
            || source.settings_fingerprint != snapshot.settings_fingerprint
    }) {
        return Err("observation source Settings identity mismatch".to_owned());
    }
    Ok((snapshot, rpi, reference, open_interest))
}

fn parse_family(value: &str) -> Result<ObservationFamilyRow, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if fields.len() != 29 || fields[0] != "f" {
        return Err("invalid observation family row".to_owned());
    }
    let (available, limitations) = fields[28].split_once('.').unwrap_or((fields[28], ""));
    Ok(ObservationFamilyRow {
        family: ObservationFamily::from_code(number(&fields, 1)?)
            .map_err(|_| "unknown family code")?,
        generation: number(&fields, 2)?,
        last_sequence: number(&fields, 3)?,
        observed: number(&fields, 4)?,
        lost: number(&fields, 5)?,
        last_receive_time_us: number(&fields, 6)?,
        availability: availability(number(&fields, 7)?)?,
        queue_capacity: number(&fields, 8)?,
        queue_depth: number(&fields, 9)?,
        queue_high_water: number(&fields, 10)?,
        loss_boundaries: number(&fields, 11)?,
        lineage_overflow: number(&fields, 12)?,
        coalesced: number(&fields, 13)?,
        freshness_us: number(&fields, 14)?,
        observed_cadence_us: number(&fields, 15)?,
        recoveries: number(&fields, 16)?,
        queue_age_us: number(&fields, 17)?,
        queue_age_max_us: number(&fields, 18)?,
        processing_latency_us: number(&fields, 19)?,
        processing_latency_max_us: number(&fields, 20)?,
        fair_service_turns: number(&fields, 21)?,
        recorder_queue_capacity: number(&fields, 22)?,
        recorder_queue_depth: number(&fields, 23)?,
        recorder_queue_high_water: number(&fields, 24)?,
        recorder_drops: number(&fields, 25)?,
        recorder_segments: number(&fields, 26)?,
        recorder_records: number(&fields, 27)?,
        recorder_available: match available {
            "0" => false,
            "1" => true,
            _ => return Err("invalid recorder availability".to_owned()),
        },
        limitations: limitations
            .split('.')
            .filter(|code| !code.is_empty())
            .map(|code| {
                code.parse()
                    .map_err(|_| "invalid limitation code".to_owned())
            })
            .collect::<Result<_, _>>()?,
    })
}

fn parse_source(value: &str) -> Result<ObservationSourceRow, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if fields.len() != 10 || fields[0] != "s" {
        return Err("invalid observation source row".to_owned());
    }
    v2_market_observation::PairIdentity::new(fields[4])
        .map_err(|_| "invalid source pair identity")?;
    Ok(ObservationSourceRow {
        family: ObservationFamily::from_code(number(&fields, 1)?)
            .map_err(|_| "unknown source family code")?,
        venue: v2_market_observation::VenueId::from_code(number(&fields, 2)?)
            .map_err(|_| "unknown venue code")?,
        market_family: v2_market_observation::MarketFamily::from_code(number(&fields, 3)?)
            .map_err(|_| "unknown market family code")?,
        pair: fields[4].to_owned(),
        route: v2_market_observation::SourceRoute::from_code(number(&fields, 5)?)
            .map_err(|_| "unknown source route code")?,
        provenance: v2_market_observation::IdentityProvenance::from_code(number(&fields, 6)?)
            .map_err(|_| "unknown identity provenance code")?,
        source_generation: number(&fields, 7)?,
        settings_revision: number(&fields, 8)?,
        settings_fingerprint: number(&fields, 9)?,
    })
}

fn parse_coverage(value: &str) -> Result<ObservationCoverageRow, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if fields.len() != 4 || fields[0] != "c" {
        return Err("invalid observation coverage row".to_owned());
    }
    let row = ObservationCoverageRow {
        family: ObservationFamily::from_code(number(&fields, 1)?)
            .map_err(|_| "unknown coverage family code")?,
        retained: number(&fields, 2)?,
        complete: number(&fields, 3)?,
    };
    if row.complete > row.retained {
        return Err("observation coverage exceeds retained samples".to_owned());
    }
    Ok(row)
}

fn parse_metric(value: &str) -> Result<ObservationMetricRow, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if fields.len() != 10 || fields[0] != "m" {
        return Err("invalid observation metric row".to_owned());
    }
    let (state, limitations) = split_limitations(fields[9])?;
    let present = match fields[5] {
        "0" => false,
        "1" => true,
        _ => return Err("invalid observation metric presence".to_owned()),
    };
    let bits = number::<u64>(&fields, 6)?;
    if (present && !f64::from_bits(bits).is_finite()) || (!present && bits != 0) {
        return Err("non-finite observation metric".to_owned());
    }
    Ok(ObservationMetricRow {
        metric: v2_market_observation::MetricId::from_code(number(&fields, 1)?)
            .map_err(|_| "unknown metric code")?,
        formula: v2_market_observation::FormulaId::from_code(number(&fields, 2)?)
            .map_err(|_| "unknown formula code")?,
        unit: v2_runtime_core::MeasurementUnit::from_code(fields[3])
            .map_err(|_| "unknown metric unit")?,
        window_us: number(&fields, 4)?,
        value_bits: present.then_some(bits),
        observed_at_us: number(&fields, 7)?,
        age_us: number(&fields, 8)?,
        availability: availability(state.parse().map_err(|_| "invalid metric state")?)?,
        limitations,
    })
}

fn split_limitations(value: &str) -> Result<(&str, Vec<u16>), String> {
    let (state, codes) = value.split_once('.').unwrap_or((value, ""));
    let limitations = codes
        .split('.')
        .filter(|code| !code.is_empty())
        .map(|code| {
            code.parse()
                .map_err(|_| "invalid metric limitation".to_owned())
        })
        .collect::<Result<_, _>>()?;
    Ok((state, limitations))
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing observation field")?
        .parse()
        .map_err(|_| "invalid observation number".to_owned())
}

fn availability(code: u8) -> Result<&'static str, String> {
    match code {
        1 => Ok("WARMING"),
        2 => Ok("AUTHORITATIVE"),
        3 => Ok("PARTIAL"),
        4 => Ok("STALE"),
        5 => Ok("UNAVAILABLE"),
        _ => Err("unknown availability code".to_owned()),
    }
}
