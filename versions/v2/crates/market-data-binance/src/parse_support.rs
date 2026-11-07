use serde_json::Value;
use v2_runtime_core::{
    AggressorSide, ExactBookLevel, InstrumentGrid, SourceIdentity, SourceVenue, millis_to_micros,
};

pub(crate) fn identity(
    data: &Value,
    venue: SourceVenue,
    sequence_key: &str,
    event_time_us: u64,
    receive_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Result<SourceIdentity, String> {
    Ok(SourceIdentity {
        venue,
        instrument: required_text(data, "s")?.to_owned(),
        sequence: integer(data, sequence_key).unwrap_or(event_time_us),
        event_time_us,
        receive_time_us,
        source_revision,
        source_fingerprint,
    })
}

pub(crate) fn aggressor_side(data: &Value) -> AggressorSide {
    if data.get("m").and_then(Value::as_bool).unwrap_or(false) {
        AggressorSide::Sell
    } else {
        AggressorSide::Buy
    }
}

pub(crate) fn required_text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    text(value, key).ok_or_else(|| format!("missing text field {key}"))
}

pub(crate) fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(crate) fn integer(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

pub(crate) fn required_integer(value: &Value, key: &str) -> Result<u64, String> {
    integer(value, key).ok_or_else(|| format!("missing integer field {key}"))
}

pub(crate) fn millis(value: &Value, key: &str) -> Result<Option<u64>, String> {
    integer(value, key)
        .map(millis_to_micros)
        .transpose()
        .map_err(|_| format!("timestamp {key} overflows microseconds"))
}

pub(crate) fn decimal(value: &Value, key: &str) -> Result<f64, String> {
    required_text(value, key)?
        .parse::<f64>()
        .map_err(|error| format!("invalid decimal {key}: {error}"))
}

pub(crate) fn optional_decimal(value: &Value, key: &str) -> Result<Option<f64>, String> {
    text(value, key)
        .map(|value| {
            value
                .parse::<f64>()
                .map_err(|error| format!("invalid decimal {key}: {error}"))
        })
        .transpose()
}

pub(crate) fn levels(
    value: Option<&Value>,
    grid: InstrumentGrid,
) -> Result<Vec<ExactBookLevel>, String> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| "missing book levels".to_owned())?
        .iter()
        .map(|level| {
            let values = level
                .as_array()
                .ok_or_else(|| "invalid book level".to_owned())?;
            if values.len() < 2 {
                return Err("incomplete book level".to_owned());
            }
            let price = values[0]
                .as_str()
                .ok_or_else(|| "invalid book price".to_owned())?;
            let quantity = values[1]
                .as_str()
                .ok_or_else(|| "invalid book quantity".to_owned())?;
            grid.parse_exact_level(price, quantity)
                .map_err(|error| format!("off-grid book level: {error}"))
        })
        .collect()
}
