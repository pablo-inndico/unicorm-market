use serde_json::Value;
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, LiquidationEvent, MarkPriceEvent, MarketEvent,
    OpenInterestSample, ReferencePriceEvent, SourceIdentity, SourceVenue, SpotBookEvent,
    SpotTradeEvent, TradeEvent,
};

use crate::{
    DatasetRecord,
    semantic_decode::{decode_delta, decode_snapshot},
    semantic_replay::{
        SemanticReplayError, optional_f64, optional_u64, required_bool, required_f64, required_str,
        semantic_error,
    },
};

pub(crate) fn decode_market_event(
    record: &DatasetRecord,
    payload: &Value,
    row: usize,
) -> Result<MarketEvent, SemanticReplayError> {
    let kind = required_str(payload, "kind", row)?;
    match kind {
        "depth_snapshot" => Ok(MarketEvent::DepthSnapshot(decode_snapshot(
            record, payload, row,
        )?)),
        "depth_delta" => Ok(MarketEvent::Depth(decode_delta(record, payload, row)?)),
        "trade" => Ok(MarketEvent::Trade(TradeEvent {
            symbol: record.instrument.clone(),
            trade_id: record.sequence,
            price: required_f64(payload, "price", row)?,
            quantity: required_f64(payload, "quantity", row)?,
            exchange_time_us: record.event_time_us,
            received_time_us: record.receive_time_us,
        })),
        "mark_price" => Ok(MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: record.instrument.clone(),
            mark_price: required_f64(payload, "price", row)?,
            exchange_time_us: record.event_time_us,
            received_time_us: record.receive_time_us,
        })),
        "aggressor_trade" => Ok(MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: source(record, SourceVenue::FuturesPerpetual),
            side: side(payload, row)?,
            price: required_f64(payload, "price", row)?,
            quantity: required_f64(payload, "quantity", row)?,
        })),
        "reference_price" => Ok(MarketEvent::ReferencePrice(ReferencePriceEvent {
            source: source(record, SourceVenue::FuturesPerpetual),
            mark_price: required_f64(payload, "mark", row)?,
            index_price: optional_f64(payload, "index", row)?,
            estimated_settle_price: optional_f64(payload, "estimated_settle", row)?,
            funding_rate: optional_f64(payload, "funding", row)?,
            next_funding_time_us: optional_u64(payload, "next_funding_time_us", row)?,
        })),
        "open_interest" => Ok(MarketEvent::OpenInterest(OpenInterestSample {
            source: source(record, SourceVenue::FuturesPerpetual),
            open_interest_base: required_f64(payload, "base", row)?,
            requested_cadence_us: crate::semantic_replay::required_u64(
                payload,
                "requested_cadence_us",
                row,
            )?,
            observed_cadence_us: optional_u64(payload, "observed_cadence_us", row)?,
            rate_limited: required_bool(payload, "rate_limited", row)?,
        })),
        "liquidation" => Ok(MarketEvent::Liquidation(LiquidationEvent {
            source: source(record, SourceVenue::FuturesPerpetual),
            side: side(payload, row)?,
            price: required_f64(payload, "price", row)?,
            original_quantity: required_f64(payload, "original_quantity", row)?,
            filled_quantity: required_f64(payload, "filled_quantity", row)?,
            partial_coverage: required_bool(payload, "partial_coverage", row)?,
        })),
        "spot_trade" => Ok(MarketEvent::SpotTrade(SpotTradeEvent {
            source: source(record, SourceVenue::Spot),
            side: side(payload, row)?,
            price: required_f64(payload, "price", row)?,
            quantity: required_f64(payload, "quantity", row)?,
        })),
        "spot_book" => Ok(MarketEvent::SpotBook(SpotBookEvent {
            source: source(record, SourceVenue::Spot),
            best_bid: required_f64(payload, "best_bid", row)?,
            bid_quantity: required_f64(payload, "bid_quantity", row)?,
            best_ask: required_f64(payload, "best_ask", row)?,
            ask_quantity: required_f64(payload, "ask_quantity", row)?,
        })),
        _ => Err(semantic_error(
            row,
            format!("unsupported market payload kind {kind}"),
        )),
    }
}

fn source(record: &DatasetRecord, venue: SourceVenue) -> SourceIdentity {
    SourceIdentity {
        venue,
        instrument: record.instrument.clone(),
        sequence: record.sequence,
        event_time_us: record.event_time_us,
        receive_time_us: record.receive_time_us,
        source_revision: record.source_revision,
        source_fingerprint: record.source_fingerprint,
    }
}

fn side(payload: &Value, row: usize) -> Result<AggressorSide, SemanticReplayError> {
    match required_str(payload, "side", row)? {
        "buy" => Ok(AggressorSide::Buy),
        "sell" => Ok(AggressorSide::Sell),
        _ => Err(semantic_error(row, "invalid aggressor side")),
    }
}
