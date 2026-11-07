use crate::{
    BookValidity, LatencyDistribution, LatencyReadiness, LatencySummary, MarketPricePoint,
    MarketVisualLevel, QueueSnapshot, SessionState,
};

/// Validates the opaque appendix framing without interpreting its payload.
pub(crate) fn validate_observation_appendix(value: &str) -> Result<(), String> {
    let mut parts = value.split(':');
    if parts.next() != Some("obs1") {
        return Err("unsupported observation appendix version".to_owned());
    }
    let encoded_length = parts
        .next()
        .ok_or_else(|| "invalid observation appendix length".to_owned())?;
    let payload = parts
        .next()
        .ok_or_else(|| "invalid observation appendix payload".to_owned())?;
    if parts.next().is_some() {
        return Err("invalid observation appendix framing".to_owned());
    }
    let length = encoded_length
        .parse::<usize>()
        .map_err(|_| "invalid observation appendix length".to_owned())?;
    if encoded_length != length.to_string()
        || length > super::operator_wire::MAX_OBSERVATION_APPENDIX_BYTES
    {
        return Err("invalid observation appendix length".to_owned());
    }
    if payload.len() % 2 != 0
        || !payload
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("invalid observation appendix hexadecimal".to_owned());
    }
    if payload.len() / 2 != length {
        return Err("observation appendix length mismatch".to_owned());
    }
    Ok(())
}

pub(crate) fn encode_levels(values: &[MarketVisualLevel]) -> String {
    values
        .iter()
        .map(|level| {
            format!(
                "{},{},{}",
                level.price, level.quantity, level.cumulative_quote
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn encode_series(values: &[MarketPricePoint]) -> String {
    values
        .iter()
        .map(|point| format!("{},{}", point.timestamp_us, point.price))
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn decode_levels(value: &str) -> Result<Vec<MarketVisualLevel>, String> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    value
        .split(';')
        .map(|row| {
            let columns = row.split(',').collect::<Vec<_>>();
            if columns.len() != 3 {
                return Err("invalid market depth".to_owned());
            }
            Ok(MarketVisualLevel {
                price: parse_number(columns[0])?,
                quantity: parse_number(columns[1])?,
                cumulative_quote: parse_number(columns[2])?,
            })
        })
        .collect()
}

pub(crate) fn decode_series(value: &str) -> Result<Vec<MarketPricePoint>, String> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    value
        .split(';')
        .map(|row| {
            let columns = row.split(',').collect::<Vec<_>>();
            if columns.len() != 2 {
                return Err("invalid price series".to_owned());
            }
            Ok(MarketPricePoint {
                timestamp_us: columns[0]
                    .parse()
                    .map_err(|_| "invalid series timestamp".to_owned())?,
                price: parse_number(columns[1])?,
            })
        })
        .collect()
}

pub(crate) fn queue(fields: &[&str], start: usize) -> Result<QueueSnapshot, String> {
    Ok(QueueSnapshot {
        capacity: integer(fields, start)? as usize,
        depth: integer(fields, start + 1)? as usize,
        high_water_mark: integer(fields, start + 2)? as usize,
        drops: integer(fields, start + 3)?,
        coalesced: integer(fields, start + 4)?,
        oldest_age_us: integer(fields, start + 5)?,
    })
}

pub(crate) fn latency(fields: &[&str], start: usize) -> Result<LatencySummary, String> {
    Ok(LatencySummary {
        count: 0,
        p50_us: integer(fields, start)?,
        p95_us: integer(fields, start + 1)?,
        p99_us: integer(fields, start + 2)?,
        max_us: integer(fields, start + 3)?,
    })
}

pub(crate) fn push_distribution(fields: &mut Vec<String>, value: LatencyDistribution) {
    fields.extend([
        optional_u64(value.current_us),
        value.count.to_string(),
        value.capacity.to_string(),
        optional_u64(value.p50_us),
        optional_u64(value.p95_us),
        optional_u64(value.p99_us),
        optional_u64(value.max_us),
        value.readiness.as_str().to_owned(),
        value.rejected_samples.to_string(),
    ]);
}

pub(crate) fn distribution(fields: &[&str], start: usize) -> Result<LatencyDistribution, String> {
    if fields.len() <= start {
        return Ok(LatencyDistribution::default());
    }
    Ok(LatencyDistribution {
        current_us: optional_u64_value(fields[start])?,
        count: integer(fields, start + 1)? as usize,
        capacity: integer(fields, start + 2)? as usize,
        p50_us: optional_u64_value(fields[start + 3])?,
        p95_us: optional_u64_value(fields[start + 4])?,
        p99_us: optional_u64_value(fields[start + 5])?,
        max_us: optional_u64_value(fields[start + 6])?,
        readiness: LatencyReadiness::parse(fields[start + 7])
            .ok_or_else(|| "invalid latency readiness".to_owned())?,
        rejected_samples: integer(fields, start + 8)?,
    })
}

fn optional_u64(value: Option<u64>) -> String {
    value.map_or_else(String::new, |number| number.to_string())
}

fn optional_u64_value(value: &str) -> Result<Option<u64>, String> {
    if value.is_empty() {
        Ok(None)
    } else {
        value
            .parse()
            .map(Some)
            .map_err(|_| "invalid optional integer snapshot".to_owned())
    }
}

pub(crate) fn validity(value: &str) -> Result<BookValidity, String> {
    match value {
        "VALID" => Ok(BookValidity::Valid),
        "STALE" => Ok(BookValidity::Stale),
        "GAP_DETECTED" => Ok(BookValidity::GapDetected),
        "UNAVAILABLE" => Ok(BookValidity::Unavailable),
        _ => Err("invalid book validity".to_owned()),
    }
}

pub(crate) fn session(value: SessionState) -> &'static str {
    match value {
        SessionState::Open => "OPEN",
        SessionState::Closed => "CLOSED",
    }
}

pub(crate) fn clean(value: &str) -> String {
    value.replace('|', "/")
}

pub(crate) fn option_number(value: Option<f64>) -> String {
    value.map_or_else(String::new, |number| number.to_string())
}

pub(crate) fn optional_number(value: &str) -> Result<Option<f64>, String> {
    if value.is_empty() {
        Ok(None)
    } else {
        parse_number(value).map(Some)
    }
}

pub(crate) fn optional_integer(value: &str) -> Option<u64> {
    value.parse::<u64>().ok().filter(|number| *number != 0)
}

pub(crate) fn number(fields: &[&str], index: usize) -> Result<f64, String> {
    parse_number(fields[index])
}

fn parse_number(value: &str) -> Result<f64, String> {
    value
        .parse()
        .map_err(|_| "invalid numeric snapshot".to_owned())
}

pub(crate) fn integer(fields: &[&str], index: usize) -> Result<u64, String> {
    fields[index]
        .parse()
        .map_err(|_| "invalid integer snapshot".to_owned())
}
