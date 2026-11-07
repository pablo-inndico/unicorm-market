use v2_market_observation::{FormulaId, LimitationCode, MetricId};
use v2_runtime_core::MeasurementUnit;

mod dataset;
#[cfg(test)]
mod dataset_spec;
mod rows;

pub(super) fn lines(view: &OpenInterestView) -> Vec<ratatui::text::Line<'static>> {
    rows::lines(view)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct OpenInterestView {
    current: Option<CurrentRow>,
    current_quality: QualityRow,
    relative: MetricRow,
    marked: MetricRow,
    history: HistoryRow,
    dataset: Option<dataset::DatasetView>,
}

#[derive(Clone, Debug, PartialEq)]
struct QualityRow {
    samples: u64,
    drops: u64,
    rate_limits: u64,
    failures: u64,
    backoff_us: u64,
    queue_depth: usize,
    queue_capacity: usize,
    availability: &'static str,
    limitations: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
struct CurrentRow {
    value: f64,
    generation: u64,
    sequence: u64,
    age_us: u64,
    requested_cadence_us: u64,
    observed_cadence_us: u64,
    rate_limited: bool,
    limitations: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
struct MetricRow {
    value: Option<f64>,
    unit: MeasurementUnit,
    age_us: u64,
    availability: &'static str,
    limitations: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
struct HistoryRow {
    enabled: bool,
    generation: u64,
    received: u64,
    persisted: u64,
    lost: u64,
    late: u64,
    requests: u64,
    rate_limits: u64,
    source_dropped: u64,
    queue_depth: usize,
    queue_high_water: usize,
    backoff_us: u64,
    age_us: u64,
    observed_cadence_us: u64,
    duplicate_rows: u64,
    changed_tuple_rows: u64,
    temporal_regression_rows: u64,
    settings_mismatch_rows: u64,
    availability: &'static str,
    limitations: Vec<u16>,
    source_limitations: Vec<u16>,
}

pub(super) fn parse(
    section: &str,
    revision: u64,
    fingerprint: u64,
) -> Result<OpenInterestView, String> {
    let fields = section.split(',').collect::<Vec<_>>();
    let schema = number::<u32>(&fields, 1)?;
    if fields.first().copied() != Some("oi1")
        || !matches!((schema, fields.len()), (1, 67) | (2, 74) | (3, 82))
    {
        return Err("invalid open-interest section".to_owned());
    }
    if number::<u64>(&fields, 2)? != revision || number::<u64>(&fields, 3)? != fingerprint {
        return Err("open-interest Settings identity mismatch".to_owned());
    }
    let present = boolean(&fields, 4)?;
    let current_bits = number::<u64>(&fields, 5)?;
    let current = present
        .then(|| {
            let value = f64::from_bits(current_bits);
            if !value.is_finite() || value < 0.0 {
                return Err("invalid current open interest".to_owned());
            }
            Ok(CurrentRow {
                value,
                generation: number(&fields, 6)?,
                sequence: number(&fields, 7)?,
                age_us: number(&fields, 9)?,
                requested_cadence_us: number(&fields, 10)?,
                observed_cadence_us: number(&fields, 11)?,
                rate_limited: boolean(&fields, 12)?,
                limitations: limitation_codes(fields[13])?,
            })
        })
        .transpose()?;
    if !present && fields[5..13].iter().any(|value| *value != "0") {
        return Err("absent current open interest carries values".to_owned());
    }
    if fields[14] != "q" {
        return Err("missing current OI quality row".to_owned());
    }
    let current_quality = QualityRow {
        samples: number(&fields, 15)?,
        drops: number(&fields, 16)?,
        rate_limits: number(&fields, 17)?,
        failures: number(&fields, 18)?,
        backoff_us: number(&fields, 21)?,
        queue_capacity: number(&fields, 22)?,
        queue_depth: number(&fields, 23)?,
        availability: availability(number(&fields, 25)?)?,
        limitations: limitation_codes(fields[26])?,
    };
    let relative = parse_metric(
        &fields,
        27,
        MetricId::OpenInterestChange,
        FormulaId::OpenInterestChangeV1,
        MeasurementUnit::Ratio,
    )?;
    let marked = parse_metric(
        &fields,
        38,
        MetricId::OpenInterestMarkedQuoteAmount,
        FormulaId::OpenInterestMarkedQuoteAmountV1,
        MeasurementUnit::QuoteAmount,
    )?;
    if fields[49] != "h" || fields[59] != "s" {
        return Err("missing historical OI dataset row".to_owned());
    }
    let source_limitations = limitation_codes(fields[66])?;
    let extension = if schema >= 2 {
        if fields[67] != "x" {
            return Err("missing historical OI extension".to_owned());
        }
        let values = [
            number::<u64>(&fields, 68)?,
            number::<u64>(&fields, 69)?,
            number::<u64>(&fields, 70)?,
            number::<u64>(&fields, 71)?,
            number::<u64>(&fields, 72)?,
            number::<u64>(&fields, 73)?,
        ];
        if (!boolean(&fields, 50)? || number::<u64>(&fields, 56)? == 0)
            && values.iter().any(|value| *value != 0)
        {
            return Err("inactive historical OI carries extension values".to_owned());
        }
        values
    } else {
        [0; 6]
    };
    Ok(OpenInterestView {
        dataset: (schema == 3)
            .then(|| dataset::parse(&fields, revision, fingerprint))
            .transpose()?,
        current,
        current_quality,
        relative,
        marked,
        history: HistoryRow {
            enabled: boolean(&fields, 50)?,
            generation: number(&fields, 51)?,
            received: number(&fields, 52)?,
            persisted: number(&fields, 53)?,
            lost: number(&fields, 54)?,
            late: number(&fields, 55)?,
            requests: number(&fields, 60)?,
            rate_limits: number(&fields, 61)?,
            source_dropped: number(&fields, 62)?,
            queue_depth: number(&fields, 63)?,
            queue_high_water: number(&fields, 64)?,
            backoff_us: number(&fields, 65)?,
            age_us: extension[0],
            observed_cadence_us: extension[1],
            duplicate_rows: extension[2],
            changed_tuple_rows: extension[3],
            temporal_regression_rows: extension[4],
            settings_mismatch_rows: extension[5],
            availability: availability(number(&fields, 57)?)?,
            limitations: limitation_codes(fields[58])?,
            source_limitations,
        },
    })
}

fn parse_metric(
    fields: &[&str],
    start: usize,
    expected_metric: MetricId,
    expected_formula: FormulaId,
    expected_unit: MeasurementUnit,
) -> Result<MetricRow, String> {
    if fields[start] != "m" {
        return Err("missing open-interest metric row".to_owned());
    }
    let metric =
        MetricId::from_code(number(fields, start + 1)?).map_err(|_| "invalid OI metric")?;
    let formula =
        FormulaId::from_code(number(fields, start + 2)?).map_err(|_| "invalid OI formula")?;
    let unit =
        MeasurementUnit::from_code(fields[start + 3]).map_err(|_| "invalid OI metric unit")?;
    if metric != expected_metric || formula != expected_formula || unit != expected_unit {
        return Err("open-interest metric identity mismatch".to_owned());
    }
    let present = boolean(fields, start + 5)?;
    let bits = number::<u64>(fields, start + 6)?;
    let value = present.then(|| f64::from_bits(bits));
    if value.is_some_and(|value| !value.is_finite()) || (!present && bits != 0) {
        return Err("invalid open-interest metric value".to_owned());
    }
    if value.is_some_and(|value| {
        (expected_metric == MetricId::OpenInterestChange && value < -1.0)
            || (expected_metric == MetricId::OpenInterestMarkedQuoteAmount && value < 0.0)
    }) {
        return Err("open-interest metric value outside its formula domain".to_owned());
    }
    Ok(MetricRow {
        value,
        unit,
        age_us: number(fields, start + 8)?,
        availability: availability(number(fields, start + 9)?)?,
        limitations: limitation_codes(fields[start + 10])?,
    })
}

fn limitation_codes(value: &str) -> Result<Vec<u16>, String> {
    if value == "-" {
        return Ok(Vec::new());
    }
    value
        .split('.')
        .map(|code| {
            let code = code
                .parse()
                .map_err(|_| "invalid OI limitation".to_owned())?;
            LimitationCode::from_code(code).map_err(|_| "unknown OI limitation".to_owned())?;
            Ok(code)
        })
        .collect()
}

fn boolean(fields: &[&str], index: usize) -> Result<bool, String> {
    match fields.get(index).copied() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err("invalid OI boolean".to_owned()),
    }
}

fn availability(value: u8) -> Result<&'static str, String> {
    match value {
        1 => Ok("WARMING"),
        2 => Ok("AUTHORITATIVE"),
        3 => Ok("PARTIAL"),
        4 => Ok("STALE"),
        5 => Ok("UNAVAILABLE"),
        _ => Err("invalid OI availability".to_owned()),
    }
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing OI field")?
        .parse()
        .map_err(|_| "invalid OI number".to_owned())
}
