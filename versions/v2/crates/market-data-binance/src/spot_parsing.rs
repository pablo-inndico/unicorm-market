//! Spot route payloads: aggregate trades and the best quote of each side.
//!
//! The best quote comes from the top-5 partial book every 100 ms. A socket
//! that also carries `bookTicker` on a liquid pair was measured delivering
//! its trades seconds behind the venue, while trades alone or with the
//! partial book stayed within about 0.7 s (thread of 2026-12-13).
use serde_json::Value;
use v2_runtime_core::{MarketEvent, SourceIdentity, SourceVenue, SpotBookEvent, SpotTradeEvent};

use crate::parse_support::{aggressor_side, decimal, identity, integer, millis, text};

/// The spot stream that carries the best quote of each side.
pub const SPOT_QUOTE_STREAM: &str = "depth5@100ms";

/// The two streams the spot route subscribes for `symbol`, lower case.
#[must_use]
pub fn spot_streams(symbol: &str) -> [String; 2] {
    [
        format!("{symbol}@aggTrade"),
        format!("{symbol}@{SPOT_QUOTE_STREAM}"),
    ]
}

/// Parses one spot payload, bare or wrapped in a combined-stream envelope.
pub fn parse_spot_event(
    payload: &str,
    received_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Result<Option<MarketEvent>, String> {
    let root: Value = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let data = root.get("data").unwrap_or(&root);
    let event_time_us = millis(data, "E")?.unwrap_or(received_time_us);
    let stamp = (
        event_time_us,
        received_time_us,
        source_revision,
        source_fingerprint,
    );
    if data.get("lastUpdateId").is_some() {
        return partial_book(&root, data, stamp);
    }
    // The spot venue sends its book ticker without an event type: it is
    // known by its fields, the update id and the best quote of each side.
    let untyped_quote = ["u", "b", "B", "a", "A"]
        .iter()
        .all(|field| data.get(field).is_some());
    let kind = match text(data, "e") {
        Some(kind) => kind,
        None if untyped_quote => "bookTicker",
        None => "",
    };
    let source = |key| {
        identity(
            data,
            SourceVenue::Spot,
            key,
            stamp.0,
            stamp.1,
            stamp.2,
            stamp.3,
        )
    };
    match kind {
        "aggTrade" => Ok(Some(MarketEvent::SpotTrade(SpotTradeEvent {
            source: source("a")?,
            side: aggressor_side(data),
            price: decimal(data, "p")?,
            quantity: decimal(data, "q")?,
        }))),
        "bookTicker" => Ok(Some(MarketEvent::SpotBook(SpotBookEvent {
            source: source("u")?,
            best_bid: decimal(data, "b")?,
            bid_quantity: decimal(data, "B")?,
            best_ask: decimal(data, "a")?,
            ask_quantity: decimal(data, "A")?,
        }))),
        _ => Ok(None),
    }
}

/// The partial book names no symbol: the envelope's stream does. A bare
/// frame or a side with no level is no quote.
fn partial_book(
    root: &Value,
    data: &Value,
    (event_time_us, received_time_us, source_revision, source_fingerprint): (u64, u64, u64, u64),
) -> Result<Option<MarketEvent>, String> {
    let Some(symbol) = text(root, "stream").and_then(|stream| stream.split('@').next()) else {
        return Ok(None);
    };
    let best = |side: &str| -> Result<Option<(f64, f64)>, String> {
        let Some(level) = data
            .get(side)
            .and_then(Value::as_array)
            .and_then(|l| l.first())
        else {
            return Ok(None);
        };
        let field = |index: usize| -> Result<f64, String> {
            level
                .get(index)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("invalid {side} level"))?
                .parse::<f64>()
                .map_err(|error| format!("invalid {side} level: {error}"))
        };
        Ok(Some((field(0)?, field(1)?)))
    };
    let (Some((best_bid, bid_quantity)), Some((best_ask, ask_quantity))) =
        (best("bids")?, best("asks")?)
    else {
        return Ok(None);
    };
    Ok(Some(MarketEvent::SpotBook(SpotBookEvent {
        source: SourceIdentity {
            venue: SourceVenue::Spot,
            instrument: symbol.to_ascii_uppercase(),
            sequence: integer(data, "lastUpdateId").unwrap_or(event_time_us),
            event_time_us,
            receive_time_us: received_time_us,
            source_revision,
            source_fingerprint,
        },
        best_bid,
        bid_quantity,
        best_ask,
        ask_quantity,
    })))
}

#[cfg(test)]
#[path = "spot_parsing_spec.rs"]
mod spec;
