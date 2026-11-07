use serde_json::Value;
use v2_runtime_core::{BaseQuantity, InstrumentGrid, MarketEvent, PriceQuotePerBase, UnixMicros};

use crate::parse_support::{decimal, integer, millis, optional_decimal, required_text, text};
use crate::{
    AdapterConfig, FuturesMarketFamily, SourceProvenance, SourceProvenanceAuthority,
    parsing::parse_event_data,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AggregateTradeIdentityProvenance {
    RouteConfigured,
    PayloadVerified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AggregateTradeRejection {
    IdentityMismatch,
    InvalidTradeIdentity,
    InvalidPrice,
    InvalidQuantity,
    InvalidMakerFlag,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AggregateTradeRejectionBoundary {
    pub reason: AggregateTradeRejection,
    pub market_family: FuturesMarketFamily,
    pub pair: Option<AdapterPairIdentity>,
    pub source_generation: u64,
    pub provider_sequence: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdapterPairIdentity {
    bytes: [u8; 24],
    len: u8,
}

impl AdapterPairIdentity {
    pub fn new(value: &str) -> Result<Self, AggregateTradeRejection> {
        if !(5..=24).contains(&value.len())
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            return Err(AggregateTradeRejection::InvalidTradeIdentity);
        }
        let mut bytes = [0; 24];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("adapter pair identity is ASCII")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AggregateTradeCompanion {
    pub market_family: FuturesMarketFamily,
    pub identity_provenance: AggregateTradeIdentityProvenance,
    pub payload_identity_missing: bool,
    pub pair: AdapterPairIdentity,
    pub aggregate_id: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
    pub price: PriceQuotePerBase,
    pub total_quantity: BaseQuantity,
    pub non_rpi_quantity: Option<BaseQuantity>,
    pub buyer_is_maker: bool,
    pub source_generation: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl AggregateTradeCompanion {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        market_family: FuturesMarketFamily,
        identity_provenance: AggregateTradeIdentityProvenance,
        payload_identity_missing: bool,
        pair: &str,
        aggregate_id: u64,
        event_time_us: UnixMicros,
        receive_time_us: UnixMicros,
        price: PriceQuotePerBase,
        total_quantity: BaseQuantity,
        non_rpi_quantity: Option<BaseQuantity>,
        buyer_is_maker: bool,
        source_generation: u64,
        source_revision: u64,
        source_fingerprint: u64,
    ) -> Result<Self, AggregateTradeRejection> {
        let pair = AdapterPairIdentity::new(pair)?;
        if aggregate_id == 0 || source_generation == 0 {
            return Err(AggregateTradeRejection::InvalidTradeIdentity);
        }
        if receive_time_us < event_time_us || !price.is_finite() || price <= 0.0 {
            return Err(AggregateTradeRejection::InvalidPrice);
        }
        if !total_quantity.is_finite()
            || total_quantity < 0.0
            || non_rpi_quantity
                .is_some_and(|value| !value.is_finite() || value < 0.0 || value > total_quantity)
        {
            return Err(AggregateTradeRejection::InvalidQuantity);
        }
        Ok(Self {
            market_family,
            identity_provenance,
            payload_identity_missing,
            pair,
            aggregate_id,
            event_time_us,
            receive_time_us,
            price,
            total_quantity,
            non_rpi_quantity,
            buyer_is_maker,
            source_generation,
            source_revision,
            source_fingerprint,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AggregateTradeCompanionDisposition {
    NotApplicable,
    Available(AggregateTradeCompanion),
    Rejected(AggregateTradeRejectionBoundary),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedFuturesEvent {
    pub event: MarketEvent,
    pub companion: AggregateTradeCompanionDisposition,
    /// Optional richer liquidation facts from this same decoded message.
    pub liquidation: Option<crate::liquidation::LiquidationCompanionDisposition>,
}

/// Parses one Futures payload once and projects both canonical and companion facts.
pub fn parse_event_with_companion(
    payload: &str,
    received_time_us: u64,
    config: &AdapterConfig,
    source_generation: u64,
    grid: InstrumentGrid,
    provenance: &SourceProvenanceAuthority,
) -> Result<Option<ParsedFuturesEvent>, String> {
    let root: Value = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let data = root.get("data").unwrap_or(&root);
    let event_time_us = millis(data, "E")?.unwrap_or(received_time_us);
    let current = provenance.load();
    let Some(event) = parse_event_data(
        data,
        received_time_us,
        current.source_revision,
        current.source_fingerprint,
        source_generation,
        grid,
        event_time_us,
    )?
    else {
        return Ok(None);
    };
    let companion = if text(data, "e") == Some("aggTrade") {
        parse_companion(
            data,
            event_time_us,
            received_time_us,
            config,
            source_generation,
            current,
        )
    } else {
        AggregateTradeCompanionDisposition::NotApplicable
    };
    let liquidation =
        crate::liquidation::project(data, received_time_us, config, source_generation, current);
    Ok(Some(ParsedFuturesEvent {
        event,
        companion,
        liquidation,
    }))
}

pub(crate) fn parse_companion(
    data: &Value,
    event_time_us: u64,
    receive_time_us: u64,
    config: &AdapterConfig,
    source_generation: u64,
    provenance: SourceProvenance,
) -> AggregateTradeCompanionDisposition {
    let rejected = |reason| {
        AggregateTradeCompanionDisposition::Rejected(AggregateTradeRejectionBoundary {
            reason,
            market_family: config.market_family,
            pair: AdapterPairIdentity::new(&config.pair).ok(),
            source_generation,
            provider_sequence: integer(data, "a").unwrap_or(0),
            event_time_us,
            receive_time_us,
        })
    };
    let payload_family = match data.get("st") {
        None => None,
        Some(value) => match value.as_u64() {
            Some(1) => Some(FuturesMarketFamily::UsdM),
            Some(2) => Some(FuturesMarketFamily::CoinM),
            _ => return rejected(AggregateTradeRejection::IdentityMismatch),
        },
    };
    let payload_pair = match data.get("ps") {
        None => None,
        Some(value) => match value.as_str() {
            Some(value) => Some(value),
            None => return rejected(AggregateTradeRejection::IdentityMismatch),
        },
    };
    if required_text(data, "s").ok() != Some(config.symbol.as_str())
        || payload_family.is_some_and(|value| value != config.market_family)
        || payload_pair.is_some_and(|value| value != config.pair)
        || source_generation == 0
    {
        return rejected(AggregateTradeRejection::IdentityMismatch);
    }
    let Some(aggregate_id) = integer(data, "a") else {
        return rejected(AggregateTradeRejection::InvalidTradeIdentity);
    };
    let Ok(price) = decimal(data, "p") else {
        return rejected(AggregateTradeRejection::InvalidPrice);
    };
    if !price.is_finite() || price <= 0.0 {
        return rejected(AggregateTradeRejection::InvalidPrice);
    }
    let Ok(total_quantity) = decimal(data, "q") else {
        return rejected(AggregateTradeRejection::InvalidQuantity);
    };
    let Ok(non_rpi_quantity) = optional_decimal(data, "nq") else {
        return rejected(AggregateTradeRejection::InvalidQuantity);
    };
    if !total_quantity.is_finite()
        || total_quantity < 0.0
        || non_rpi_quantity
            .is_some_and(|value| !value.is_finite() || value < 0.0 || value > total_quantity)
    {
        return rejected(AggregateTradeRejection::InvalidQuantity);
    }
    let Some(buyer_is_maker) = data.get("m").and_then(Value::as_bool) else {
        return rejected(AggregateTradeRejection::InvalidMakerFlag);
    };
    let identity_provenance = if payload_family.is_some() && payload_pair.is_some() {
        AggregateTradeIdentityProvenance::PayloadVerified
    } else {
        AggregateTradeIdentityProvenance::RouteConfigured
    };
    AggregateTradeCompanion::new(
        config.market_family,
        identity_provenance,
        payload_family.is_none() || payload_pair.is_none(),
        &config.pair,
        aggregate_id,
        event_time_us,
        receive_time_us,
        price,
        total_quantity,
        non_rpi_quantity,
        buyer_is_maker,
        source_generation,
        provenance.source_revision,
        provenance.source_fingerprint,
    )
    .map_or_else(rejected, AggregateTradeCompanionDisposition::Available)
}
