use super::{
    TOP_TRADER_ACCOUNT_PERIOD_US, TopTraderAccountAccess, TopTraderAccountRatioError as E,
    TopTraderAccountRatioRequest, TopTraderAccountRatioResponse, TopTraderAccountRatioSample,
};
use crate::{FuturesMarketFamily, sampled_worker::MAXIMUM_RESPONSE_BYTES};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use v2_runtime_core::{UnixMicros, millis_to_micros, validate_fraction};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderRow {
    symbol: Value,
    #[serde(rename = "longShortRatio")]
    long_short_ratio: Value,
    #[serde(rename = "longAccount")]
    long_account: Value,
    #[serde(rename = "shortAccount")]
    short_account: Value,
    timestamp: Value,
}

// Struct derives also accept positional sequences; the provider requires a map.
struct ObjectRow(ProviderRow);
struct ObjectVisitor;

impl<'de> Deserialize<'de> for ObjectRow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ObjectVisitor)
    }
}

impl<'de> Visitor<'de> for ObjectVisitor {
    type Value = ObjectRow;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a top-account object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        ProviderRow::deserialize(MapAccessDeserializer::new(map)).map(ObjectRow)
    }
}

/// Decodes the fixed F2 route without reconstructing provider values or authenticating HTTP.
/// Access is metadata; the transport still requires an independent private secret handle.
pub fn parse_top_trader_account_ratio_response(
    body: &str,
    request: &TopTraderAccountRatioRequest,
    request_started_us: UnixMicros,
    received_at_us: UnixMicros,
) -> Result<TopTraderAccountRatioResponse, E> {
    match request.access {
        TopTraderAccountAccess::Missing => return Err(E::MissingCredential),
        TopTraderAccountAccess::Rejected => return Err(E::RejectedCredential),
        TopTraderAccountAccess::Ready {
            rotation_generation: 0,
        } => return Err(E::InvalidRequest),
        TopTraderAccountAccess::Ready { .. } => {}
    }
    if request.market_family != FuturesMarketFamily::UsdM
        || request.period_us != TOP_TRADER_ACCOUNT_PERIOD_US
        || request.source_revision == 0
        || request.sampler_generation == 0
        || request.request_sequence == 0
    {
        return Err(E::InvalidRequest);
    }
    if request_started_us == 0 || received_at_us < request_started_us {
        return Err(E::InvalidClock);
    }
    if body.len() > MAXIMUM_RESPONSE_BYTES {
        return Err(E::ResponseTooLarge);
    }
    let rows: Vec<ObjectRow> = serde_json::from_str(body).map_err(|error| {
        if error.is_data() {
            E::UnexpectedFields
        } else {
            E::InvalidJson
        }
    })?;
    let row = match rows.as_slice() {
        [] => {
            return Ok(TopTraderAccountRatioResponse::NotReported {
                request: *request,
                request_started_us,
                received_at_us,
            });
        }
        [row] => &row.0,
        _ => return Err(E::InvalidShape),
    };
    if row.symbol.as_str() != Some(request.symbol.as_str()) {
        return Err(E::InvalidSymbol);
    }
    let long_short_ratio = nonnegative_decimal(&row.long_short_ratio)?;
    let long_account_fraction = nonnegative_decimal(&row.long_account)?;
    let short_account_fraction = nonnegative_decimal(&row.short_account)?;
    validate_fraction(long_account_fraction).map_err(|_| E::InvalidValue)?;
    validate_fraction(short_account_fraction).map_err(|_| E::InvalidValue)?;
    let timestamp = row
        .timestamp
        .as_u64()
        .filter(|&time| time > 0)
        .ok_or(E::InvalidProviderTime)?;
    let period_end_us = millis_to_micros(timestamp).map_err(|_| E::InvalidProviderTime)?;
    if period_end_us > received_at_us {
        return Err(E::InvalidProviderTime);
    }
    Ok(TopTraderAccountRatioResponse::Reported(
        TopTraderAccountRatioSample {
            request: *request,
            long_short_ratio,
            long_account_fraction,
            short_account_fraction,
            period_end_us,
            request_started_us,
            received_at_us,
        },
    ))
}

fn nonnegative_decimal(value: &Value) -> Result<f64, E> {
    let text = value.as_str().ok_or(E::InvalidValue)?;
    let parsed = text.parse::<f64>().map_err(|_| E::InvalidValue)?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(E::InvalidValue);
    }
    // A nonzero decimal underflow is not an observed provider zero.
    if parsed == 0.0
        && text
            .split(['e', 'E'])
            .next()
            .unwrap_or("")
            .bytes()
            .any(|byte| matches!(byte, b'1'..=b'9'))
    {
        return Err(E::InvalidValue);
    }
    Ok(parsed)
}
