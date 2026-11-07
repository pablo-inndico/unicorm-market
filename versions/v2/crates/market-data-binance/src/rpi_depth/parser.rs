use std::collections::BTreeSet;

use serde_json::Value;
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, millis_to_micros};

use super::contract::{
    MAX_RPI_FRAME_BYTES, MAX_RPI_LEVEL_UPDATES, MAX_RPI_LEVELS_PER_SIDE, MAX_RPI_REST_BODY_BYTES,
    RpiDepthDelta, RpiDepthError, RpiDepthErrorCode, RpiDepthIdentity, RpiDepthParseContext,
    RpiDepthPayload, RpiDepthSnapshot,
};
use super::metadata::{
    RpiDepthMetadata, RpiDepthMetadataEndpoint, RpiDepthMetadataFilter, require_metadata_context,
    require_usd_m,
};
pub fn rpi_stream_name(symbol: &str) -> String {
    format!("{}@rpiDepth@500ms", symbol.to_ascii_lowercase())
}

pub fn parse_rpi_instrument_grid(
    payload: &[u8],
    identity: &RpiDepthIdentity,
    metadata_fetch_time_us: u64,
    source_generation: u64,
) -> Result<RpiDepthMetadata, RpiDepthError> {
    require_usd_m(identity)?;
    if metadata_fetch_time_us == 0 || source_generation == 0 {
        return Err(invalid("RPI metadata provenance must be causal"));
    }
    let root = parse_json(
        payload,
        MAX_RPI_REST_BODY_BYTES,
        "RPI REST metadata exceeds 4 MiB",
    )?;
    let symbols = root
        .get("symbols")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("exchangeInfo symbols are absent"))?;
    let matches = symbols
        .iter()
        .filter(|value| text(value, "symbol").is_some_and(|value| same(value, &identity.symbol)))
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::AmbiguousProviderMetadata,
            "exchangeInfo must contain exactly one configured symbol",
        ));
    }
    let entry = matches[0];
    require_same(entry, "pair", &identity.pair)?;
    require_same(entry, "contractType", "PERPETUAL")?;
    require_same(entry, "quoteAsset", "USDT")?;
    require_same(entry, "marginAsset", "USDT")?;
    let filters = entry
        .get("filters")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("exchangeInfo filters are absent"))?;
    let tick = unique_filter(filters, "PRICE_FILTER", "tickSize")?;
    let lot = unique_filter(filters, "LOT_SIZE", "stepSize")?;
    let grid = InstrumentGrid::from_increments(tick, lot)
        .map_err(|error| invalid(format!("invalid exact grid: {error}")))?;
    Ok(RpiDepthMetadata {
        symbol: identity.symbol.clone(),
        pair: identity.pair.clone(),
        market_family: identity.market_family,
        grid,
        metadata_fetch_time_us,
        source_generation,
        endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
        price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
    })
}

pub fn parse_rpi_snapshot(
    payload: &[u8],
    metadata: &RpiDepthMetadata,
    context: &RpiDepthParseContext,
) -> Result<RpiDepthPayload, RpiDepthError> {
    require_usd_m(&context.identity)?;
    require_metadata_context(metadata, context)?;
    if context.apply_ordinal != 0 {
        return Err(invalid("snapshot apply ordinal must be zero"));
    }
    let root = parse_provider_frame(payload)?;
    let bids = levels(&root, "bids", metadata.grid, MAX_RPI_LEVELS_PER_SIDE)?;
    let asks = levels(&root, "asks", metadata.grid, MAX_RPI_LEVELS_PER_SIDE)?;
    let value = RpiDepthSnapshot {
        identity: context.identity.clone(),
        last_update_id: integer(&root, "lastUpdateId")?,
        event_time_us: millis(&root, "E")?,
        transaction_time_us: millis(&root, "T")?,
        transport_receive_time_us: context.transport_receive_time_us,
        admission_time_us: context.admission_time_us,
        source_generation: context.source_generation,
        apply_ordinal: context.apply_ordinal,
        grid: metadata.grid,
        metadata_fetch_time_us: metadata.metadata_fetch_time_us,
        metadata_endpoint: metadata.endpoint,
        price_filter: metadata.price_filter,
        quantity_filter: metadata.quantity_filter,
        bids,
        asks,
        provider_hides_crossed_levels: true,
    };
    let parsed = RpiDepthPayload::Snapshot(value);
    require_charged_bound(&parsed)?;
    Ok(parsed)
}

pub fn parse_rpi_delta(
    payload: &[u8],
    metadata: &RpiDepthMetadata,
    context: &RpiDepthParseContext,
) -> Result<RpiDepthPayload, RpiDepthError> {
    require_usd_m(&context.identity)?;
    require_metadata_context(metadata, context)?;
    if context.apply_ordinal == 0 {
        return Err(invalid("delta apply ordinal must be positive"));
    }
    let root = parse_provider_frame(payload)?;
    require_same(&root, "e", "depthUpdate")?;
    require_same(&root, "s", &context.identity.symbol)?;
    require_same(&root, "ps", &context.identity.pair)?;
    require_stream_type(&root)?;
    let bids = levels(&root, "b", metadata.grid, MAX_RPI_LEVEL_UPDATES)?;
    let asks = levels(&root, "a", metadata.grid, MAX_RPI_LEVEL_UPDATES)?;
    if bids.len().saturating_add(asks.len()) > MAX_RPI_LEVEL_UPDATES {
        return Err(oversized("RPI delta exceeds 2,000 level updates"));
    }
    let first_update_id = integer(&root, "U")?;
    let final_update_id = integer(&root, "u")?;
    let previous_final_update_id = integer(&root, "pu")?;
    if first_update_id > final_update_id || previous_final_update_id >= first_update_id {
        return Err(invalid("invalid RPI update sequence range"));
    }
    let value = RpiDepthDelta {
        identity: context.identity.clone(),
        event_time_us: millis(&root, "E")?,
        transaction_time_us: millis(&root, "T")?,
        first_update_id,
        final_update_id,
        previous_final_update_id,
        transport_receive_time_us: context.transport_receive_time_us,
        admission_time_us: context.admission_time_us,
        source_generation: context.source_generation,
        apply_ordinal: context.apply_ordinal,
        grid: metadata.grid,
        metadata_fetch_time_us: metadata.metadata_fetch_time_us,
        metadata_endpoint: metadata.endpoint,
        price_filter: metadata.price_filter,
        quantity_filter: metadata.quantity_filter,
        bids,
        asks,
    };
    let parsed = RpiDepthPayload::Delta(value);
    require_charged_bound(&parsed)?;
    Ok(parsed)
}

fn parse_provider_frame(payload: &[u8]) -> Result<Value, RpiDepthError> {
    parse_json(
        payload,
        MAX_RPI_FRAME_BYTES,
        "RPI JSON frame exceeds 256 KiB",
    )
}

fn parse_json(
    payload: &[u8],
    maximum_bytes: usize,
    oversized_message: &'static str,
) -> Result<Value, RpiDepthError> {
    if payload.len() > maximum_bytes {
        return Err(oversized(oversized_message));
    }
    serde_json::from_slice(payload).map_err(|error| invalid(format!("invalid RPI JSON: {error}")))
}

fn levels(
    root: &Value,
    key: &str,
    grid: InstrumentGrid,
    maximum: usize,
) -> Result<Vec<ExactBookLevel>, RpiDepthError> {
    let values = root
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(format!("missing RPI levels {key}")))?;
    if values.len() > maximum {
        return Err(oversized(format!("RPI levels {key} exceed bound")));
    }
    let mut prices = BTreeSet::new();
    values
        .iter()
        .map(|value| {
            let pair = value
                .as_array()
                .filter(|pair| pair.len() == 2)
                .ok_or_else(|| invalid(format!("invalid RPI level {key}")))?;
            let price = pair[0]
                .as_str()
                .ok_or_else(|| invalid("RPI price is not decimal text"))?;
            let quantity = pair[1]
                .as_str()
                .ok_or_else(|| invalid("RPI quantity is not decimal text"))?;
            if price.starts_with('-') || quantity.starts_with('-') {
                return Err(invalid("negative RPI price or quantity"));
            }
            let level = grid
                .parse_exact_level(price, quantity)
                .map_err(|error| invalid(format!("off-grid RPI level: {error}")))?;
            if !prices.insert(level.price) {
                return Err(RpiDepthError::new(
                    RpiDepthErrorCode::AmbiguousProviderMetadata,
                    "duplicate same-side RPI price",
                ));
            }
            Ok(level)
        })
        .collect()
}

fn require_stream_type(root: &Value) -> Result<(), RpiDepthError> {
    let valid = root
        .get("st")
        .is_some_and(|value| value.as_u64() == Some(1) || value.as_str() == Some("1"));
    valid.then_some(()).ok_or_else(|| {
        RpiDepthError::new(
            RpiDepthErrorCode::IdentityMismatch,
            "RPI stream family code is not USD-M",
        )
    })
}

fn unique_filter<'a>(
    filters: &'a [Value],
    kind: &str,
    key: &str,
) -> Result<&'a str, RpiDepthError> {
    let matches = filters
        .iter()
        .filter(|value| text(value, "filterType") == Some(kind))
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::AmbiguousProviderMetadata,
            format!("expected exactly one {kind}"),
        ));
    }
    text(matches[0], key).ok_or_else(|| invalid(format!("missing {kind}.{key}")))
}

fn require_same(root: &Value, key: &str, expected: &str) -> Result<(), RpiDepthError> {
    text(root, key)
        .is_some_and(|actual| same(actual, expected))
        .then_some(())
        .ok_or_else(|| {
            RpiDepthError::new(
                RpiDepthErrorCode::IdentityMismatch,
                format!("RPI identity mismatch for {key}"),
            )
        })
}

fn require_charged_bound(payload: &RpiDepthPayload) -> Result<(), RpiDepthError> {
    (payload.charged_bytes() <= MAX_RPI_FRAME_BYTES)
        .then_some(())
        .ok_or_else(|| oversized("RPI normalized payload exceeds byte bound"))
}

fn text<'a>(root: &'a Value, key: &str) -> Option<&'a str> {
    root.get(key).and_then(Value::as_str)
}

fn same(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn integer(root: &Value, key: &str) -> Result<u64, RpiDepthError> {
    root.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(format!("missing integer field {key}")))
}

fn millis(root: &Value, key: &str) -> Result<u64, RpiDepthError> {
    millis_to_micros(integer(root, key)?)
        .map_err(|_| invalid(format!("timestamp {key} overflows microseconds")))
}

fn invalid(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::InvalidProviderValue, message)
}

fn oversized(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::OversizedPayload, message)
}
