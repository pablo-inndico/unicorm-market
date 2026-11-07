use serde_json::Value;
use v2_runtime_core::InstrumentGrid;

use crate::parse_support::text;

/// Extracts the exchange tick/lot grid for one symbol from exchangeInfo.
pub fn parse_instrument_grid(symbol: &str, payload: &Value) -> Result<InstrumentGrid, String> {
    let entry = payload
        .get("symbols")
        .and_then(Value::as_array)
        .and_then(|symbols| {
            symbols.iter().find(|entry| {
                text(entry, "symbol").is_some_and(|value| value.eq_ignore_ascii_case(symbol))
            })
        })
        .ok_or_else(|| "symbol is absent from exchangeInfo".to_owned())?;
    let filters = entry
        .get("filters")
        .and_then(Value::as_array)
        .ok_or_else(|| "exchangeInfo filters are absent".to_owned())?;
    let tick = filter_value(filters, "PRICE_FILTER", "tickSize")?;
    let lot = filter_value(filters, "LOT_SIZE", "stepSize")?;
    InstrumentGrid::from_increments(tick, lot).map_err(|error| error.to_string())
}

fn filter_value<'a>(filters: &'a [Value], filter_type: &str, key: &str) -> Result<&'a str, String> {
    filters
        .iter()
        .find(|filter| text(filter, "filterType") == Some(filter_type))
        .and_then(|filter| text(filter, key))
        .ok_or_else(|| format!("missing {filter_type}.{key}"))
}
