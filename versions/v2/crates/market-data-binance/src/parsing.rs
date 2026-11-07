use serde_json::Value;
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, DepthDelta, DepthSnapshot, InstrumentGrid,
    LiquidationEvent, MarkPriceEvent, MarketEvent, OpenInterestSample, ReferencePriceEvent,
    SourceIdentity, SourceVenue, SpotBookEvent, SpotTradeEvent, TradeEvent,
};

use crate::parse_support::{
    aggressor_side, decimal, identity, integer, levels, millis, optional_decimal, required_integer,
    required_text, text,
};

/// Parse a futures combined-stream payload with settings provenance.
pub fn parse_event_with_source(
    payload: &str,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Result<Option<MarketEvent>, String> {
    parse_event_with_grid(
        payload,
        received_time_us,
        source_revision,
        source_fingerprint,
        1,
        InstrumentGrid::decimal_atoms(),
    )
}

/// Parses one futures payload with an explicit depth-source generation and grid.
pub fn parse_event_with_grid(
    payload: &str,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
    source_generation: u64,
    grid: InstrumentGrid,
) -> Result<Option<MarketEvent>, String> {
    let root: Value = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let data = root.get("data").unwrap_or(&root);
    let event_time_us = millis(data, "E")?.unwrap_or(received_time_us);
    parse_event_data(
        data,
        received_time_us,
        source_revision,
        source_fingerprint,
        source_generation,
        grid,
        event_time_us,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn parse_event_data(
    data: &Value,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
    source_generation: u64,
    grid: InstrumentGrid,
    event_time_us: u64,
) -> Result<Option<MarketEvent>, String> {
    match text(data, "e").unwrap_or_default() {
        "trade" => Ok(Some(MarketEvent::Trade(TradeEvent {
            symbol: required_text(data, "s")?.to_owned(),
            trade_id: integer(data, "t").unwrap_or_default(),
            price: decimal(data, "p")?,
            quantity: decimal(data, "q")?,
            exchange_time_us: event_time_us,
            received_time_us,
        }))),
        "aggTrade" => Ok(Some(MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: identity(
                data,
                SourceVenue::FuturesPerpetual,
                "a",
                event_time_us,
                received_time_us,
                source_revision,
                source_fingerprint,
            )?,
            side: aggressor_side(data),
            price: decimal(data, "p")?,
            quantity: decimal(data, "q")?,
        }))),
        "depthUpdate" => {
            let first_update_id = required_integer(data, "U")?;
            let final_update_id = required_integer(data, "u")?;
            let previous_final_update_id = required_integer(data, "pu")?;
            if first_update_id == 0
                || first_update_id > final_update_id
                || previous_final_update_id >= final_update_id
                || source_generation == 0
            {
                return Err("contradictory depth sequence".to_owned());
            }
            Ok(Some(MarketEvent::Depth(DepthDelta {
                symbol: required_text(data, "s")?.to_owned(),
                first_update_id,
                final_update_id,
                previous_final_update_id: Some(previous_final_update_id),
                source_generation,
                grid,
                bids: levels(data.get("b"), grid)?,
                asks: levels(data.get("a"), grid)?,
                exchange_time_us: event_time_us,
                received_time_us,
            })))
        }
        "markPriceUpdate" if data.get("i").is_some() => {
            Ok(Some(MarketEvent::ReferencePrice(ReferencePriceEvent {
                source: identity(
                    data,
                    SourceVenue::FuturesPerpetual,
                    "E",
                    event_time_us,
                    received_time_us,
                    source_revision,
                    source_fingerprint,
                )?,
                mark_price: decimal(data, "p")?,
                index_price: optional_decimal(data, "i")?,
                estimated_settle_price: optional_decimal(data, "P")?,
                funding_rate: optional_decimal(data, "r")?,
                next_funding_time_us: millis(data, "T")?,
            })))
        }
        "markPriceUpdate" => Ok(Some(MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: required_text(data, "s")?.to_owned(),
            mark_price: decimal(data, "p")?,
            exchange_time_us: event_time_us,
            received_time_us,
        }))),
        "forceOrder" => {
            parse_liquidation(data, received_time_us, source_revision, source_fingerprint).map(Some)
        }
        "" | "listenKeyExpired" | "ACCOUNT_UPDATE" => Ok(None),
        _ => Ok(None),
    }
}

/// Compatibility parser used by fixtures that do not carry settings provenance.
pub fn parse_event(payload: &str, received_time_us: u64) -> Result<Option<MarketEvent>, String> {
    parse_event_with_source(payload, received_time_us, 0, 0)
}

pub fn parse_spot_event(
    payload: &str,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Result<Option<MarketEvent>, String> {
    let root: Value = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let data = root.get("data").unwrap_or(&root);
    let event_time_us = millis(data, "E")?.unwrap_or(received_time_us);
    match text(data, "e").unwrap_or_default() {
        "aggTrade" => Ok(Some(MarketEvent::SpotTrade(SpotTradeEvent {
            source: identity(
                data,
                SourceVenue::Spot,
                "a",
                event_time_us,
                received_time_us,
                source_revision,
                source_fingerprint,
            )?,
            side: aggressor_side(data),
            price: decimal(data, "p")?,
            quantity: decimal(data, "q")?,
        }))),
        "bookTicker" => Ok(Some(MarketEvent::SpotBook(SpotBookEvent {
            source: identity(
                data,
                SourceVenue::Spot,
                "u",
                event_time_us,
                received_time_us,
                source_revision,
                source_fingerprint,
            )?,
            best_bid: decimal(data, "b")?,
            bid_quantity: decimal(data, "B")?,
            best_ask: decimal(data, "a")?,
            ask_quantity: decimal(data, "A")?,
        }))),
        _ => Ok(None),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn parse_open_interest(
    payload: &str,
    received_time_us: u64,
    sample_id: u64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    source_revision: u64,
    source_fingerprint: u64,
    rate_limited: bool,
) -> Result<MarketEvent, String> {
    let data: Value = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let event_time_us = millis(&data, "time")?.unwrap_or(received_time_us);
    Ok(MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: required_text(&data, "symbol")?.to_owned(),
            sequence: sample_id,
            event_time_us,
            receive_time_us: received_time_us,
            source_revision,
            source_fingerprint,
        },
        open_interest_base: decimal(&data, "openInterest")?,
        requested_cadence_us,
        observed_cadence_us,
        rate_limited,
    }))
}

fn parse_liquidation(
    data: &Value,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Result<MarketEvent, String> {
    let order = data
        .get("o")
        .ok_or_else(|| "missing liquidation order".to_owned())?;
    let event_time_us = millis(order, "T")?
        .or(millis(data, "E")?)
        .unwrap_or(received_time_us);
    let source = SourceIdentity {
        venue: SourceVenue::FuturesPerpetual,
        instrument: required_text(order, "s")?.to_owned(),
        sequence: event_time_us,
        event_time_us,
        receive_time_us: received_time_us,
        source_revision,
        source_fingerprint,
    };
    Ok(MarketEvent::Liquidation(LiquidationEvent {
        source,
        side: if text(order, "S") == Some("BUY") {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        },
        price: decimal(order, "p")?,
        original_quantity: decimal(order, "q")?,
        filled_quantity: optional_decimal(order, "z")?.unwrap_or(0.0),
        partial_coverage: true,
    }))
}

pub fn parse_snapshot(
    symbol: &str,
    payload: &Value,
    received_time_us: u64,
) -> Result<DepthSnapshot, String> {
    parse_snapshot_with_grid(
        symbol,
        payload,
        received_time_us,
        1,
        InstrumentGrid::decimal_atoms(),
    )
}

pub fn parse_snapshot_with_grid(
    symbol: &str,
    payload: &Value,
    received_time_us: u64,
    source_generation: u64,
    grid: InstrumentGrid,
) -> Result<DepthSnapshot, String> {
    if source_generation == 0 {
        return Err("source generation must be positive".to_owned());
    }
    Ok(DepthSnapshot {
        symbol: symbol.to_ascii_uppercase(),
        last_update_id: integer(payload, "lastUpdateId")
            .ok_or_else(|| "missing snapshot update id".to_owned())?,
        source_generation,
        grid,
        bids: levels(payload.get("bids"), grid)?,
        asks: levels(payload.get("asks"), grid)?,
        exchange_time_us: received_time_us,
        received_time_us,
    })
}
