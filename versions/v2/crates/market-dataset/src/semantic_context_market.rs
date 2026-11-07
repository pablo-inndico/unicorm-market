use std::sync::Arc;

use serde_json::Value;
use v2_runtime_core::{
    BookDepth, BookLevel, BookValidity, ExactBookLevel, InstrumentGrid, MarketStateSnapshot,
    PriceTicks, QuantityLots,
};

use crate::semantic_replay::{
    SemanticReplayError, optional_u64, required_bool, required_i64, required_str, required_u64,
    semantic_error,
};

pub(crate) fn decode_market_state(
    value: &Value,
    row: usize,
) -> Result<MarketStateSnapshot, SemanticReplayError> {
    Ok(MarketStateSnapshot {
        symbol: required_str(value, "symbol", row)?.to_owned(),
        depth: decode_depth(required_u64(value, "depth", row)?, row)?,
        validity: decode_validity(required_str(value, "validity", row)?, row)?,
        source_generation: required_u64(value, "source_generation", row)?,
        first_update_id: required_u64(value, "first_update_id", row)?,
        last_update_id: required_u64(value, "last_update_id", row)?,
        previous_final_update_id: optional_u64(value, "previous_final_update_id", row)?,
        last_exchange_time_us: required_u64(value, "last_exchange_time_us", row)?,
        last_receive_time_us: required_u64(value, "last_receive_time_us", row)?,
        bids: Arc::from(decode_display_levels(value, "bids", row)?),
        asks: Arc::from(decode_display_levels(value, "asks", row)?),
        exact_bids: Arc::from(decode_exact_levels(value, "exact_bids", row)?),
        exact_asks: Arc::from(decode_exact_levels(value, "exact_asks", row)?),
        retained_bid_levels: usize_value(value, "retained_bid_levels", row)?,
        retained_ask_levels: usize_value(value, "retained_ask_levels", row)?,
        requested_view_levels: usize_value(value, "requested_view_levels", row)?,
        bid_view_coverage_bps: u16_value(value, "bid_view_coverage_bps", row)?,
        ask_view_coverage_bps: u16_value(value, "ask_view_coverage_bps", row)?,
        canonical_depth_limit: usize_value(value, "canonical_depth_limit", row)?,
        canonical_policy_version: u16_value(value, "canonical_policy_version", row)?,
        grid: decode_grid(value, row)?,
        checksum: required_u64(value, "checksum", row)?,
        gap_count: required_u64(value, "gap_count", row)?,
        update_count: required_u64(value, "update_count", row)?,
        loss_reason: optional_string(value, "loss_reason", row)?,
        deep_refresh_required: required_bool(value, "deep_refresh_required", row)?,
    })
}

fn decode_grid(value: &Value, row: usize) -> Result<InstrumentGrid, SemanticReplayError> {
    let value = value
        .get("grid")
        .ok_or_else(|| semantic_error(row, "missing context grid"))?;
    InstrumentGrid {
        schema_version: u16_value(value, "version", row)?,
        decimal_scale: u32::try_from(required_u64(value, "scale", row)?)
            .map_err(|_| semantic_error(row, "grid scale overflow"))?,
        tick_size_units: required_i64(value, "tick_units", row)?,
        lot_size_units: required_i64(value, "lot_units", row)?,
    }
    .validate()
    .map_err(|error| semantic_error(row, format!("invalid grid: {error}")))
}

fn decode_display_levels(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<Vec<BookLevel>, SemanticReplayError> {
    array(value, name, row)?
        .iter()
        .map(|level| {
            let pair = pair(level, name, row)?;
            Ok(BookLevel {
                price: number(&pair[0], name, row)?,
                quantity: number(&pair[1], name, row)?,
            })
        })
        .collect()
}

fn decode_exact_levels(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<Vec<ExactBookLevel>, SemanticReplayError> {
    array(value, name, row)?
        .iter()
        .map(|level| {
            let pair = pair(level, name, row)?;
            Ok(ExactBookLevel {
                price: PriceTicks(integer(&pair[0], name, row)?),
                quantity: QuantityLots(integer(&pair[1], name, row)?),
            })
        })
        .collect()
}

fn decode_depth(value: u64, row: usize) -> Result<BookDepth, SemanticReplayError> {
    match value {
        1 => Ok(BookDepth::L1),
        5 => Ok(BookDepth::L5),
        10 => Ok(BookDepth::L10),
        20 => Ok(BookDepth::L20),
        50 => Ok(BookDepth::L50),
        100 => Ok(BookDepth::L100),
        500 => Ok(BookDepth::L500),
        1_000 => Ok(BookDepth::L1000),
        _ => Err(semantic_error(row, "unsupported context depth")),
    }
}

fn decode_validity(value: &str, row: usize) -> Result<BookValidity, SemanticReplayError> {
    match value {
        "unavailable" => Ok(BookValidity::Unavailable),
        "valid" => Ok(BookValidity::Valid),
        "stale" => Ok(BookValidity::Stale),
        "gap_detected" => Ok(BookValidity::GapDetected),
        _ => Err(semantic_error(row, "unsupported context validity")),
    }
}

fn array<'a>(value: &'a Value, name: &str, row: usize) -> Result<&'a [Value], SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))
}

fn pair<'a>(value: &'a Value, name: &str, row: usize) -> Result<&'a [Value], SemanticReplayError> {
    value
        .as_array()
        .filter(|value| value.len() == 2)
        .map(Vec::as_slice)
        .ok_or_else(|| semantic_error(row, format!("invalid {name} level")))
}

fn number(value: &Value, name: &str, row: usize) -> Result<f64, SemanticReplayError> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| semantic_error(row, format!("invalid {name} number")))
}

fn integer(value: &Value, name: &str, row: usize) -> Result<i64, SemanticReplayError> {
    value
        .as_i64()
        .ok_or_else(|| semantic_error(row, format!("invalid {name} integer")))
}

fn usize_value(value: &Value, name: &str, row: usize) -> Result<usize, SemanticReplayError> {
    usize::try_from(required_u64(value, name, row)?)
        .map_err(|_| semantic_error(row, format!("{name} overflow")))
}

fn u16_value(value: &Value, name: &str, row: usize) -> Result<u16, SemanticReplayError> {
    u16::try_from(required_u64(value, name, row)?)
        .map_err(|_| semantic_error(row, format!("{name} overflow")))
}

fn optional_string(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<Option<String>, SemanticReplayError> {
    match value.get(name) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(semantic_error(row, format!("invalid {name}"))),
    }
}
