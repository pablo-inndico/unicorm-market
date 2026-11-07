use serde_json::Value;
use v2_runtime_core::{
    DepthDelta, DepthSnapshot, ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots,
};

use crate::{
    DatasetRecord,
    semantic_replay::{SemanticReplayError, required_i64, required_u64, semantic_error},
};

pub(crate) fn decode_snapshot(
    record: &DatasetRecord,
    payload: &Value,
    row: usize,
) -> Result<DepthSnapshot, SemanticReplayError> {
    Ok(DepthSnapshot {
        symbol: record.instrument.clone(),
        last_update_id: required_u64(payload, "u", row)?,
        source_generation: required_u64(payload, "generation", row)?,
        grid: decode_grid(payload, row)?,
        bids: decode_levels(payload, "bids", row)?,
        asks: decode_levels(payload, "asks", row)?,
        exchange_time_us: record.event_time_us,
        received_time_us: record.receive_time_us,
    })
}

pub(crate) fn decode_delta(
    record: &DatasetRecord,
    payload: &Value,
    row: usize,
) -> Result<DepthDelta, SemanticReplayError> {
    Ok(DepthDelta {
        symbol: record.instrument.clone(),
        first_update_id: required_u64(payload, "U", row)?,
        final_update_id: required_u64(payload, "u", row)?,
        previous_final_update_id: crate::semantic_replay::optional_u64(payload, "pu", row)?,
        source_generation: required_u64(payload, "generation", row)?,
        grid: decode_grid(payload, row)?,
        bids: decode_levels(payload, "bids", row)?,
        asks: decode_levels(payload, "asks", row)?,
        exchange_time_us: record.event_time_us,
        received_time_us: record.receive_time_us,
    })
}

fn decode_grid(payload: &Value, row: usize) -> Result<InstrumentGrid, SemanticReplayError> {
    let grid = payload
        .get("grid")
        .ok_or_else(|| semantic_error(row, "missing grid"))?;
    InstrumentGrid {
        schema_version: u16::try_from(required_u64(grid, "version", row)?)
            .map_err(|_| semantic_error(row, "grid version overflow"))?,
        decimal_scale: u32::try_from(required_u64(grid, "scale", row)?)
            .map_err(|_| semantic_error(row, "grid scale overflow"))?,
        tick_size_units: required_i64(grid, "tick_units", row)?,
        lot_size_units: required_i64(grid, "lot_units", row)?,
    }
    .validate()
    .map_err(|error| semantic_error(row, format!("invalid grid: {error}")))
}

fn decode_levels(
    payload: &Value,
    name: &str,
    row: usize,
) -> Result<Vec<ExactBookLevel>, SemanticReplayError> {
    payload
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))?
        .iter()
        .map(|level| {
            let values = level
                .as_array()
                .filter(|values| values.len() == 2)
                .ok_or_else(|| semantic_error(row, format!("invalid {name} level")))?;
            let price = values[0]
                .as_i64()
                .ok_or_else(|| semantic_error(row, format!("invalid {name} price")))?;
            let quantity = values[1]
                .as_i64()
                .ok_or_else(|| semantic_error(row, format!("invalid {name} quantity")))?;
            Ok(ExactBookLevel {
                price: PriceTicks(price),
                quantity: QuantityLots(quantity),
            })
        })
        .collect()
}
