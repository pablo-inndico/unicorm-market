use super::*;
use crate::{
    AdapterConfig, SourceProvenance,
    parse_support::{decimal, millis, text},
};
use serde_json::Value;

pub(crate) fn project(
    data: &Value,
    receive_time_us: u64,
    config: &AdapterConfig,
    source_generation: u64,
    provenance: SourceProvenance,
) -> Option<LiquidationCompanionDisposition> {
    if text(data, "e") != Some("forceOrder") {
        return None;
    }
    Some(
        match normalize(data, receive_time_us, config, source_generation, provenance) {
            Ok(value) => LiquidationCompanionDisposition::Available(value),
            Err(reason) => {
                LiquidationCompanionDisposition::Rejected(LiquidationRejectionBoundary {
                    route: config.route,
                    reason,
                    symbol: LiquidationSymbol::new(&config.symbol),
                    pair: AdapterPairIdentity::new(&config.pair).ok(),
                    market_family: config.market_family,
                    source_generation,
                    source_revision: provenance.source_revision,
                    source_fingerprint: provenance.source_fingerprint,
                    event_time_us: millis(data, "E").ok().flatten().unwrap_or(0),
                    receive_time_us,
                })
            }
        },
    )
}

fn normalize(
    data: &Value,
    receive_time_us: u64,
    config: &AdapterConfig,
    source_generation: u64,
    provenance: SourceProvenance,
) -> Result<LiquidationCompanion, LiquidationRejection> {
    use LiquidationRejection::*;
    let order = data.get("o").ok_or(IdentityMismatch)?;
    let symbol = LiquidationSymbol::new(&config.symbol).ok_or(IdentityMismatch)?;
    let pair = AdapterPairIdentity::new(&config.pair).map_err(|_| IdentityMismatch)?;
    if source_generation == 0 || text(order, "s") != Some(symbol.as_str()) {
        return Err(IdentityMismatch);
    }
    let mut has_pair = false;
    let mut has_family = false;
    for location in [data, order] {
        if let Some(value) = location.get("ps") {
            if value.as_str() != Some(pair.as_str()) {
                return Err(IdentityMismatch);
            }
            has_pair = true;
        }
        if let Some(value) = location.get("st") {
            let expected = match config.market_family {
                FuturesMarketFamily::UsdM => 1,
                FuturesMarketFamily::CoinM => 2,
            };
            if value.as_u64() != Some(expected) {
                return Err(IdentityMismatch);
            }
            has_family = true;
        }
    }
    let event_time_us = millis(data, "E")
        .map_err(|_| InvalidTime)?
        .filter(|t| *t > 0)
        .ok_or(InvalidTime)?;
    let trade_time_us = millis(order, "T")
        .map_err(|_| InvalidTime)?
        .filter(|t| *t > 0)
        .ok_or(InvalidTime)?;
    if trade_time_us > event_time_us || event_time_us > receive_time_us {
        return Err(InvalidTime);
    }
    let side = match text(order, "S") {
        Some("BUY") => LiquidationSide::Buy,
        Some("SELL") => LiquidationSide::Sell,
        _ => return Err(InvalidSide),
    };
    let status = match text(order, "X") {
        Some("NEW") => LiquidationStatus::New,
        Some("PARTIALLY_FILLED") => LiquidationStatus::PartiallyFilled,
        Some("FILLED") => LiquidationStatus::Filled,
        Some("CANCELED") => LiquidationStatus::Canceled,
        Some("REJECTED") => LiquidationStatus::Rejected,
        Some("EXPIRED") => LiquidationStatus::Expired,
        Some("EXPIRED_IN_MATCH") => LiquidationStatus::ExpiredInMatch,
        _ => return Err(InvalidStatus),
    };
    let original_quantity = decimal(order, "q").map_err(|_| InvalidQuantity)?;
    let filled_quantity = decimal(order, "z").map_err(|_| InvalidQuantity)?;
    let last_filled_quantity = decimal(order, "l").map_err(|_| InvalidQuantity)?;
    if ![original_quantity, filled_quantity, last_filled_quantity]
        .into_iter()
        .all(|q| q.is_finite() && q >= 0.0)
        || original_quantity == 0.0
        || filled_quantity > original_quantity
        || last_filled_quantity > filled_quantity
    {
        return Err(InvalidQuantity);
    }
    let order_price = decimal(order, "p").map_err(|_| InvalidPrice)?;
    let average_price = decimal(order, "ap").map_err(|_| InvalidPrice)?;
    if !order_price.is_finite()
        || order_price <= 0.0
        || !average_price.is_finite()
        || average_price < 0.0
        || (filled_quantity > 0.0 && average_price == 0.0)
    {
        return Err(InvalidPrice);
    }
    Ok(LiquidationCompanion {
        route: config.route,
        symbol,
        pair,
        market_family: config.market_family,
        quantity_unit: match config.market_family {
            FuturesMarketFamily::UsdM => LiquidationQuantityUnit::BaseAsset,
            FuturesMarketFamily::CoinM => LiquidationQuantityUnit::Contracts,
        },
        payload_identity_missing: !has_pair || !has_family,
        side,
        status,
        order_price,
        average_price,
        original_quantity,
        last_filled_quantity,
        filled_quantity,
        event_time_us,
        trade_time_us,
        receive_time_us,
        source_generation,
        source_revision: provenance.source_revision,
        source_fingerprint: provenance.source_fingerprint,
    })
}
